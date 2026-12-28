use std::collections::{HashMap, HashSet};
use std::env;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use xiara_display::{
    ClientEvent, ClientPlacementC, CursorSprite, DisplayHandler, DisplayRect, FrameResult,
    InputEvent, InputResult,
};
use xiara_lang::load_directory;
use xiara_render::{render_cursor_sprite, ActionResult, LlrRenderer, Scene};
use xiara_vulkan::{ShaderParams, VulkanMakeup};

#[derive(Debug, Clone)]
struct DesktopAppEntry {
    id: String,
    name: String,
    exec: String,
    icon_kind: String,
    terminal: bool,
}

struct AppState {
    ui_dir: PathBuf,
    mtimes: HashMap<PathBuf, SystemTime>,
    last_poll: Instant,
    start_time: Instant,
    scene: Scene,
    renderer: LlrRenderer,
    vulkan: VulkanMakeup,
    out_pixels: Vec<u8>,
    frame_count: u64,
    max_frames: Option<u64>,
    screenshot_path: Option<PathBuf>,
    last_second: u64,
    wayland_socket: Option<String>,
    exit_code: i32,
    spawned_children: Vec<Child>,
    pending_close_client: Option<u32>,
    pending_resolution: Option<(i32, i32)>,
    pointer_down_client: Option<u32>,
    auto_launch: Option<String>,
    expected_clients: usize,
    mapped_clients_seen: usize,
    mapped_at_frame: Option<u64>,
    loading_until: Option<Instant>,
    last_frame_time: Instant,
    desktop_apps: HashMap<String, DesktopAppEntry>,
    custom_handlers: HashMap<String, Box<dyn FnMut(&mut Scene)>>,
}

impl AppState {
    fn new(width: usize, height: usize) -> Result<Self, String> {
        let ui_dir = resolve_ui_dir();
        println!("[xiaraui] loading .xiaraui files from {}", ui_dir.display());
        let doc = load_directory(&ui_dir).map_err(|e| format!("failed to load UI: {e}"))?;
        let mtimes = collect_mtimes(&ui_dir);

        let scene = Scene::from_document(&doc, width, height);
        let renderer = LlrRenderer::new(width, height);
        let vulkan = VulkanMakeup::new()?;
        println!(
            "[xiaraui] Vulkan makeup device ready: {}",
            vulkan.device_name()
        );

        let max_frames = env::var("XIARA_MAX_FRAMES")
            .ok()
            .and_then(|v| v.parse::<u64>().ok());
        let screenshot_path = env::var("XIARA_SCREENSHOT_PATH").ok().map(PathBuf::from);

        let mut custom_handlers: HashMap<String, Box<dyn FnMut(&mut Scene)>> = HashMap::new();
        custom_handlers.insert(
            "dev_hello".to_string(),
            Box::new(|scene: &mut Scene| {
                println!("[app] dev_decide handler 'dev_hello' triggered!");
                if let Some(m) = scene.menu.notifications.first_mut() {
                    m.visible = !m.visible;
                    scene.dirty.mark_rect_dirty(m.rect);
                }
            }),
        );
        let mut toggle_on = true;
        custom_handlers.insert(
            "dev_toggle_switch".to_string(),
            Box::new(move |scene: &mut Scene| {
                toggle_on = !toggle_on;
                let src = if toggle_on {
                    "assets/toggle_on.xiarauielement"
                } else {
                    "assets/toggle_off.xiarauielement"
                };
                scene.swap_element_asset("gallery_toggle", src);
                println!(
                    "[app] toggle switch -> {}",
                    if toggle_on { "ON" } else { "OFF" }
                );
            }),
        );
        for (name, msg) in [
            ("dev_card_click", "Gallery card clicked"),
            ("dev_input_click", "Input box focused"),
            ("dev_badge_click", "Badge clicked"),
        ] {
            custom_handlers.insert(
                name.to_string(),
                Box::new(move |_scene: &mut Scene| {
                    println!("[app] dev_decide handler '{name}': {msg}");
                }),
            );
        }

        let mut state = Self {
            ui_dir,
            mtimes,
            last_poll: Instant::now(),
            start_time: Instant::now(),
            scene,
            renderer,
            vulkan,
            out_pixels: vec![0; width * height * 4],
            frame_count: 0,
            max_frames,
            screenshot_path,
            last_second: u64::MAX,
            wayland_socket: None,
            exit_code: 0,
            spawned_children: Vec::new(),
            pending_close_client: None,
            pending_resolution: None,
            pointer_down_client: None,
            auto_launch: env::var("XIARA_AUTO_LAUNCH").ok().filter(|s| !s.is_empty()),
            expected_clients: env::var("XIARA_STOP_ON_CLIENT_MAP")
                .ok()
                .and_then(|v| v.parse::<usize>().ok())
                .unwrap_or(0),
            mapped_clients_seen: 0,
            mapped_at_frame: None,
            loading_until: None,
            last_frame_time: Instant::now(),
            desktop_apps: HashMap::new(),
            custom_handlers,
        };
        state.refresh_discovered_apps();
        Ok(state)
    }

    fn refresh_discovered_apps(&mut self) {
        let entries = scan_desktop_apps();
        let mut map = HashMap::with_capacity(entries.len());
        let mut menu_items = Vec::with_capacity(entries.len());
        for entry in entries {
            menu_items.push((
                entry.name.clone(),
                format!("launch_desktop:{}", entry.id),
                entry.icon_kind.clone(),
            ));
            map.insert(entry.id.clone(), entry);
        }
        let changed = map.len() != self.desktop_apps.len()
            || map.keys().any(|k| !self.desktop_apps.contains_key(k));
        self.desktop_apps = map;
        self.scene.sync_discovered_apps(&menu_items);
        if changed && !menu_items.is_empty() {
            println!(
                "[xiaraui] discovered {} extra app(s) in Apps menu: {}",
                menu_items.len(),
                menu_items
                    .iter()
                    .map(|(n, _, _)| n.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            );
        }
    }

    fn maybe_hot_reload(&mut self) {
        if self.last_poll.elapsed().as_millis() < 500 {
            return;
        }
        self.last_poll = Instant::now();
        let current = collect_mtimes(&self.ui_dir);
        if current != self.mtimes {
            match load_directory(&self.ui_dir) {
                Ok(doc) => {
                    println!("[xiaraui] hot-reloaded .xiaraui files");
                    self.scene.apply_document(&doc);
                    self.mtimes = current;
                }
                Err(e) => {
                    eprintln!("[xiaraui] hot-reload error: {e}");
                    self.mtimes = current;
                }
            }
        }
    }

    fn update_clock(&mut self) {
        let secs = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        if secs != self.last_second {
            self.last_second = secs;
            let day_secs = secs % 86400;
            let h = day_secs / 3600;
            let m = (day_secs % 3600) / 60;
            let s = day_secs % 60;
            self.scene.set_clock(format!("{h:02}:{m:02}:{s:02}"));
        }
    }

    fn show_status_notification(&mut self, title: &str, body: &str) {
        if let Some(m) = self.scene.menu.notifications.first_mut() {
            if let Some(t0) = m.texts.get_mut(0) {
                t0.text = title.to_string();
            }
            if let Some(t1) = m.texts.get_mut(1) {
                t1.text = body.to_string();
            }
            m.visible = true;
            self.scene.dirty.mark_rect_dirty(m.rect);
        }
    }

    fn resolve_paint_script() -> Option<PathBuf> {
        let candidates = [
            PathBuf::from("tools/xiara-paint/xiara_paint.py"),
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tools/xiara-paint/xiara_paint.py"),
        ];
        for c in candidates {
            if c.exists() {
                return Some(c);
            }
        }
        if let Ok(exe) = env::current_exe() {
            if let Some(dir) = exe.parent() {
                let c = dir.join("../../tools/xiara-paint/xiara_paint.py");
                if c.exists() {
                    return Some(c);
                }
            }
        }
        None
    }

    fn open_app_log(path: &str) -> (Stdio, Stdio) {
        if let Ok(f) = OpenOptions::new().create(true).truncate(true).write(true).open(path) {
            if let Ok(f2) = f.try_clone() {
                return (Stdio::from(f), Stdio::from(f2));
            }
        }
        (Stdio::null(), Stdio::null())
    }

    fn find_bin(name: &str) -> Option<PathBuf> {
        for dir in ["/usr/bin", "/bin"] {
            let p = Path::new(dir).join(name);
            if p.exists() {
                return Some(p);
            }
        }
        env::var_os("PATH").and_then(|paths| {
            env::split_paths(&paths)
                .map(|d| d.join(name))
                .find(|p| p.exists())
        })
    }

    fn resolve_nocsd_lib() -> Option<PathBuf> {
        let candidates = [
            PathBuf::from("/usr/lib64/libxiara_nocsd.so"),
            PathBuf::from("os/out/libxiara_nocsd.so"),
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../os/out/libxiara_nocsd.so"),
        ];
        candidates.into_iter().find(|p| p.exists())
    }

    fn ensure_gtk_no_csd_config() -> String {
        let gtk_cfg_home = env::var("XDG_CONFIG_HOME")
            .ok()
            .filter(|s| !s.is_empty())
            .or_else(|| env::var("HOME").ok().filter(|s| !s.is_empty()).map(|h| format!("{h}/.config")))
            .unwrap_or_else(|| "/tmp/xiara-gtk-config".to_string());
        let settings = "[Settings]\n\
gtk-decoration-layout=:\n\
gtk-dialogs-use-header=0\n";
        let css = "button.titlebutton,\n\
windowcontrols,\n\
windowcontrols > button,\n\
headerbar > button.close,\n\
headerbar > button.maximize,\n\
headerbar > button.minimize,\n\
.titlebar .titlebutton {\n\
  min-width: 0;\n\
  min-height: 0;\n\
  padding: 0;\n\
  margin: 0;\n\
  border: none;\n\
  opacity: 0;\n\
}\n\
decoration,\n\
decoration:backdrop,\n\
window.csd decoration {\n\
  box-shadow: none;\n\
  margin: 0;\n\
  padding: 0;\n\
  border: none;\n\
}\n";
        for sub in ["gtk-3.0", "gtk-4.0"] {
            let dir = format!("{gtk_cfg_home}/{sub}");
            let _ = fs::create_dir_all(&dir);
            let _ = fs::write(format!("{dir}/settings.ini"), settings);
            let _ = fs::write(format!("{dir}/gtk.css"), css);
        }
        gtk_cfg_home
    }

    fn apply_global_nocsd_env(cmd: &mut Command, sock: &str, use_preload: bool) {
        let cfg_home = Self::ensure_gtk_no_csd_config();
        cmd.env_remove("DISPLAY")
            .env_remove("DBUS_SESSION_BUS_ADDRESS")
            .env_remove("XDG_ACTIVATION_TOKEN")
            .env("XDG_CONFIG_HOME", cfg_home)
            .env("WAYLAND_DISPLAY", sock)
            .env("GDK_BACKEND", "wayland")
            .env("QT_QPA_PLATFORM", "wayland")
            .env("QT_WAYLAND_DISABLE_WINDOWDECORATION", "1")
            .env("GTK_CSD", "0")
            .env("SDL_VIDEO_WAYLAND_ALLOW_LIBDECOR", "0")
            .env("ELECTRON_OZONE_PLATFORM_HINT", "wayland");
        if use_preload {
            if let Some(nocsd) = Self::resolve_nocsd_lib() {
                cmd.env("LD_PRELOAD", nocsd);
            }
        }
    }

    fn ensure_foot_config() -> &'static str {
        let cfg = "/tmp/xiara-foot.ini";
        let _ = fs::write(
            cfg,
            "font=Liberation Mono:size=11\n\
pad=10x10\n\
shell=/usr/bin/bash\n\
[colors-dark]\n\
background=1c1c1e\n\
foreground=f8fafc\n\
[csd]\n\
preferred=server\n\
size=0\n\
border-width=0\n\
button-width=0\n",
        );
        cfg
    }

    fn spawn_gtk_app(&mut self, bin_name: &str, display_name: &str, args: &[&str], sock: &str) {
        let Some(bin) = Self::find_bin(bin_name) else {
            eprintln!("[xiaraui] {display_name} is not installed ({bin_name} missing)");
            self.show_status_notification(
                &format!("{display_name} Unavailable"),
                "Rebuild xiara-apps.ext4 (make apps-img).",
            );
            return;
        };
        let is_standalone = env::var("XIARA_OS_STANDALONE").as_deref() == Ok("1");
        let log_path = format!("/tmp/xiara-{bin_name}.log");
        let (out_io, err_io) = if is_standalone {
            (Stdio::inherit(), Stdio::inherit())
        } else {
            Self::open_app_log(&log_path)
        };
        println!("[xiaraui] launching {display_name} embedded on WAYLAND_DISPLAY={sock}");
        let _ = std::io::stdout().flush();
        let mut cmd = Command::new(bin);
        Self::apply_global_nocsd_env(&mut cmd, sock, true);
        cmd.args(args)
            .stdin(Stdio::null())
            .stdout(out_io)
            .stderr(err_io);
        match cmd.spawn() {
            Ok(child) => {
                self.spawned_children.push(child);
                self.loading_until = Some(Instant::now() + Duration::from_secs(4));
                self.scene.set_loading_bg(true);
            }
            Err(e) => {
                eprintln!("[xiaraui] failed to spawn {display_name}: {e}");
                self.show_status_notification(
                    &format!("{display_name} Error"),
                    &format!("See {log_path}"),
                );
            }
        }
    }

    fn spawn_foot_app(&mut self, display_name: &str, title: &str, extra_args: &[&str], sock: &str) {
        let Some(foot_bin) = Self::find_bin("foot") else {
            eprintln!("[xiaraui] foot terminal is not installed");
            self.show_status_notification(
                "Terminal Unavailable",
                "Rebuild xiara-apps.ext4 (make apps-img).",
            );
            return;
        };
        let cfg = Self::ensure_foot_config();
        let is_standalone = env::var("XIARA_OS_STANDALONE").as_deref() == Ok("1");
        let (out_io, err_io) = if is_standalone {
            (Stdio::inherit(), Stdio::inherit())
        } else {
            Self::open_app_log("/tmp/xiara-foot.log")
        };
        println!("[xiaraui] launching {display_name} embedded on WAYLAND_DISPLAY={sock}");
        let _ = std::io::stdout().flush();
        let mut cmd = Command::new(foot_bin);
        Self::apply_global_nocsd_env(&mut cmd, sock, true);
        cmd.args(["-c", cfg, "-T", title])
            .args(extra_args)
            .stdin(Stdio::null())
            .stdout(out_io)
            .stderr(err_io);
        match cmd.spawn() {
            Ok(child) => {
                self.spawned_children.push(child);
                self.loading_until = Some(Instant::now() + Duration::from_secs(4));
                self.scene.set_loading_bg(true);
            }
            Err(e) => {
                eprintln!("[xiaraui] failed to spawn {display_name}: {e}");
                self.show_status_notification("Terminal Error", "See /tmp/xiara-foot.log");
            }
        }
    }

    fn launch_external_app(&mut self, app: &str) {
        let Some(sock) = self.wayland_socket.clone() else {
            eprintln!("[xiaraui] cannot launch '{app}': Wayland compositor socket not ready");
            let _ = std::io::stderr().flush();
            return;
        };

        match app {
            "firefox" => {
                let Some(ff_bin) = Self::find_bin("firefox") else {
                    eprintln!("[xiaraui] Firefox is not installed in this environment (/usr/bin/firefox missing)");
                    self.show_status_notification(
                        "Firefox Unavailable",
                        "Use 'make run' on host/toolbox.",
                    );
                    return;
                };
                let profile_dir = "/tmp/xiara-firefox-profile";
                let chrome_dir = format!("{profile_dir}/chrome");
                let _ = fs::create_dir_all(&chrome_dir);
                let is_standalone = env::var("XIARA_OS_STANDALONE").as_deref() == Ok("1");
                let mut user_js = String::from(
                    "user_pref(\"toolkit.legacyUserProfileCustomizations.stylesheets\", true);\n\
user_pref(\"browser.tabs.inTitlebar\", 1);\n",
                );
                if is_standalone {
                    user_js.push_str("user_pref(\"gfx.webrender.software\", true);\n");
                }
                let _ = fs::write(format!("{profile_dir}/user.js"), user_js);
                let _ = fs::write(
                    format!("{chrome_dir}/userChrome.css"),
                    ".titlebar-buttonbox-container,\n\
.titlebar-buttonbox,\n\
.titlebar-spacer {\n\
  display: none !important;\n\
}\n",
                );

                let gtk_cfg_home = Self::ensure_gtk_no_csd_config();

                println!("[xiaraui] launching Firefox embedded on WAYLAND_DISPLAY={sock}");
                let _ = std::io::stdout().flush();
                let (out_io, err_io) = if is_standalone {
                    (Stdio::inherit(), Stdio::inherit())
                } else {
                    Self::open_app_log("/tmp/xiara-firefox.log")
                };
                let mut cmd = Command::new(ff_bin);
                cmd.env_remove("DISPLAY")
                    .env_remove("DBUS_SESSION_BUS_ADDRESS")
                    .env_remove("XDG_ACTIVATION_TOKEN")
                    .env("XDG_CONFIG_HOME", gtk_cfg_home)
                    .env("GTK_CSD", "0")
                    .env("WAYLAND_DISPLAY", &sock)
                    .env("MOZ_ENABLE_WAYLAND", "1")
                    .env("MOZ_DBUS_REMOTE", "0")
                    .env("GDK_BACKEND", "wayland")
                    .env("MOZ_DISABLE_RDD_SANDBOX", "1");
                if is_standalone {
                    cmd.env("MOZ_DISABLE_CONTENT_SANDBOX", "1")
                        .env("MOZ_DISABLE_GMP_SANDBOX", "1")
                        .env("MOZ_DISABLE_SOCKET_PROCESS_SANDBOX", "1")
                        .env("MOZ_DISABLE_UTILITY_SANDBOX", "1")
                        .env("MOZ_WEBRENDER_SOFTWARE", "1");
                }
                cmd.args([
                        "--no-remote",
                        "--new-instance",
                        "--profile",
                        profile_dir,
                        "https://example.com",
                    ])
                    .stdin(Stdio::null())
                    .stdout(out_io)
                    .stderr(err_io);
                match cmd.spawn() {
                    Ok(child) => {
                        self.spawned_children.push(child);
                        self.loading_until = Some(Instant::now() + Duration::from_secs(4));
                        self.scene.set_loading_bg(true);
                    }
                    Err(e) => {
                        eprintln!("[xiaraui] failed to spawn firefox: {e}");
                        self.show_status_notification(
                            "Firefox Launch Error",
                            "See /tmp/xiara-firefox.log",
                        );
                    }
                }
            }
            "thunar" => {
                let start_dir = env::var("HOME").unwrap_or_else(|_| "/tmp/home".to_string());
                self.spawn_gtk_app("thunar", "Thunar", &[start_dir.as_str()], &sock);
            }
            "geany" => {
                self.spawn_gtk_app("geany", "Geany", &["-i"], &sock);
            }
            "terminal" => {
                self.spawn_foot_app("Foot Terminal", "XiaraOS Terminal", &[], &sock);
            }
            "htop" => {
                if Self::find_bin("htop").is_none() {
                    eprintln!("[xiaraui] htop is not installed");
                    self.show_status_notification(
                        "htop Unavailable",
                        "Rebuild xiara-apps.ext4 (make apps-img).",
                    );
                    return;
                }
                self.spawn_foot_app(
                    "htop",
                    "System Monitor (htop)",
                    &["-e", "htop"],
                    &sock,
                );
            }
            "calculator" => {
                self.spawn_gtk_app("galculator", "Galculator", &[], &sock);
            }
            "ristretto" => {
                self.spawn_gtk_app("ristretto", "Ristretto", &[], &sock);
            }
            "paint" => {
                let Some(script) = Self::resolve_paint_script() else {
                    eprintln!("[xiaraui] XiaraPaint script not found");
                    self.show_status_notification(
                        "XiaraPaint Unavailable",
                        "Use 'make run' on host/toolbox.",
                    );
                    return;
                };
                println!(
                    "[xiaraui] launching XiaraPaint (Qt6) embedded from {} on WAYLAND_DISPLAY={sock}",
                    script.display()
                );
                let _ = std::io::stdout().flush();
                let (out_io, err_io) = Self::open_app_log("/tmp/xiara-paint.log");
                let mut cmd = Command::new("python3");
                Self::apply_global_nocsd_env(&mut cmd, &sock, false);
                cmd.arg(&script)
                    .env_remove("QT_QPA_PLATFORMTHEME")
                    .env_remove("XDG_CURRENT_DESKTOP")
                    .stdin(Stdio::null())
                    .stdout(out_io)
                    .stderr(err_io);
                match cmd.spawn() {
                    Ok(child) => {
                        self.spawned_children.push(child);
                        self.loading_until = Some(Instant::now() + Duration::from_secs(4));
                        self.scene.set_loading_bg(true);
                    }
                    Err(e) => {
                        eprintln!("[xiaraui] failed to spawn XiaraPaint: {e}");
                        self.show_status_notification(
                            "XiaraPaint Launch Error",
                            "See /tmp/xiara-paint.log",
                        );
                    }
                }
            }
            other => {
                if let Some(desktop_id) = other.strip_prefix("desktop:") {
                    if let Some(entry) = self.desktop_apps.get(desktop_id).cloned() {
                        let parts = parse_desktop_exec(&entry.exec);
                        if let Some((prog, args)) = parts.split_first() {
                            if entry.terminal {
                                let mut foot_args = vec!["-e", prog.as_str()];
                                for a in args {
                                    foot_args.push(a.as_str());
                                }
                                self.spawn_foot_app(&entry.name, &entry.name, &foot_args, &sock);
                            } else {
                                let bin_path = if Path::new(prog).is_absolute() {
                                    PathBuf::from(prog)
                                } else if let Some(found) = Self::find_bin(prog) {
                                    found
                                } else {
                                    PathBuf::from(prog)
                                };
                                let is_standalone = env::var("XIARA_OS_STANDALONE").as_deref() == Ok("1");
                                let log_path = format!("/tmp/xiara-app-{}.log", entry.id);
                                let (out_io, err_io) = if is_standalone {
                                    (Stdio::inherit(), Stdio::inherit())
                                } else {
                                    Self::open_app_log(&log_path)
                                };
                                println!(
                                    "[xiaraui] launching {} ({}) embedded on WAYLAND_DISPLAY={sock}",
                                    entry.name,
                                    bin_path.display()
                                );
                                let _ = std::io::stdout().flush();
                                let mut cmd = Command::new(&bin_path);
                                Self::apply_global_nocsd_env(&mut cmd, &sock, true);
                                cmd.args(args)
                                    .stdin(Stdio::null())
                                    .stdout(out_io)
                                    .stderr(err_io);
                                match cmd.spawn() {
                                    Ok(child) => {
                                        self.spawned_children.push(child);
                                        self.loading_until = Some(Instant::now() + Duration::from_secs(4));
                                        self.scene.set_loading_bg(true);
                                    }
                                    Err(e) => {
                                        eprintln!("[xiaraui] failed to spawn {}: {e}", entry.name);
                                        self.show_status_notification(
                                            &format!("{} Error", entry.name),
                                            &format!("See {log_path}"),
                                        );
                                    }
                                }
                            }
                        }
                    } else {
                        eprintln!("[xiaraui] desktop app not found: {desktop_id}");
                    }
                } else {
                    eprintln!("[xiaraui] unknown external app: {other}");
                }
            }
        }
    }

    fn cleanup_children(&mut self) {
        for child in &mut self.spawned_children {
            let _ = child.kill();
            let _ = child.wait();
        }
        self.spawned_children.clear();
    }

    fn render_frame(&mut self, width: usize, height: usize) -> FrameResult<'_> {
        if self.scene.width != width || self.scene.height != height {
            self.scene.resize(width, height);
            self.renderer.resize(width, height);
            self.out_pixels.resize(width * height * 4, 0);
        }

        self.maybe_hot_reload();
        self.update_clock();
        let now = Instant::now();
        let dt = now.duration_since(self.last_frame_time).as_secs_f32().min(0.1);
        self.last_frame_time = now;
        if let Some(until) = self.loading_until {
            if now >= until {
                self.loading_until = None;
                self.scene.set_loading_bg(false);
            }
        }
        self.scene.tick_cursor_animation(dt);

        // Force full shader refresh for animated shader mode 2.
        if self.scene.shader_mode == 2 {
            self.scene.dirty.mark_all_dirty();
        }

        let frame = self.renderer.render_frame(&mut self.scene);
        self.frame_count += 1;

        if self.wayland_socket.is_some() && self.frame_count >= 5 {
            if let Some(apps_csv) = self.auto_launch.take() {
                for app in apps_csv.split(',').map(str::trim).filter(|s| !s.is_empty()) {
                    self.launch_external_app(app);
                }
            }
        }

        if !frame.dirty_rects.is_empty() {
            let params = ShaderParams {
                time: self.start_time.elapsed().as_secs_f32(),
                style_mode: self.scene.shader_mode,
                cursor_pos: [self.scene.mouse.x as f32, self.scene.mouse.y as f32],
            };
            if let Err(e) = self.vulkan.apply_makeup(
                &self.renderer.pixels,
                &self.renderer.under_pixels,
                &mut self.out_pixels,
                width,
                height,
                &frame.dirty_rects,
                &frame.rounded_rects,
                params,
            ) {
                eprintln!("[xiaraui] Vulkan shader error (using raw LLR buffer): {e}");
                self.out_pixels.copy_from_slice(&self.renderer.pixels);
            }
        }

        if self.frame_count <= 5 || self.frame_count % 120 == 0 || self.max_frames.is_some() {
            println!(
                "[xiaraui] frame={} dirty_tiles={}/{} rendered={} skipped_scm={} skipped_llr={} shader_mode={}",
                self.frame_count,
                frame.stats.dirty_tiles,
                frame.stats.total_tiles,
                frame.stats.pixels_rendered,
                frame.stats.pixels_skipped_scm,
                frame.stats.pixels_skipped_llr,
                self.scene.shader_mode
            );
        }

        let should_stop = self
            .max_frames
            .map(|limit| self.frame_count >= limit)
            .unwrap_or(false)
            || (self.expected_clients > 0
                && self.mapped_clients_seen >= self.expected_clients
                && self
                    .mapped_at_frame
                    .is_some_and(|mf| self.frame_count >= mf + 30));

        if should_stop {
            if let Some(ref path) = self.screenshot_path {
                if let Err(e) = write_ppm(path, &self.out_pixels, width, height) {
                    eprintln!("[xiaraui] failed to write screenshot {}: {e}", path.display());
                } else {
                    println!("[xiaraui] wrote screenshot to {}", path.display());
                }
            }
        }

        let dirty_rects: Vec<DisplayRect> = frame
            .dirty_rects
            .iter()
            .map(|r| DisplayRect {
                x: r.x,
                y: r.y,
                w: r.w,
                h: r.h,
            })
            .collect();

        let raw_clients = self.scene.client_placements();
        let mut clients = Vec::with_capacity(raw_clients.len());
        let mut occluders = Vec::new();
        for c in &raw_clients {
            let start = occluders.len() as u32;
            for occ in &c.occluders {
                occluders.push(DisplayRect {
                    x: occ.x,
                    y: occ.y,
                    w: occ.w,
                    h: occ.h,
                });
            }
            clients.push(ClientPlacementC {
                client_id: c.client_id,
                x: c.content_rect.x,
                y: c.content_rect.y,
                w: c.content_rect.w,
                h: c.content_rect.h,
                focused: if c.focused { 1 } else { 0 },
                occluder_start: start,
                occluder_count: c.occluders.len() as u32,
            });
        }

        let cursor_sprite = if !clients.is_empty() {
            let (cx, cy, cw, ch, px) = render_cursor_sprite(&self.scene);
            Some(CursorSprite {
                x: cx,
                y: cy,
                width: cw,
                height: ch,
                pixels: px,
            })
        } else {
            None
        };

        FrameResult {
            pixels: if dirty_rects.is_empty() {
                None
            } else {
                Some(&self.out_pixels)
            },
            dirty_rects,
            should_stop,
            clients,
            occluders,
            cursor_sprite,
        }
    }

    fn dispatch_action_result(&mut self, action: ActionResult) -> bool {
        match action {
            ActionResult::Quit => true,
            ActionResult::PowerOff => {
                println!("[xiaraui] Power Off requested (exit code 42)");
                self.exit_code = 42;
                true
            }
            ActionResult::Restart => {
                println!("[xiaraui] Restart requested (exit code 43)");
                self.exit_code = 43;
                true
            }
            ActionResult::CloseClient(cid) => {
                self.pending_close_client = Some(cid);
                false
            }
            ActionResult::SetResolution(w, h) => {
                self.pending_resolution = Some((w, h));
                false
            }
            ActionResult::LaunchApp(app) => {
                self.launch_external_app(&app);
                false
            }
            ActionResult::Custom(name) => {
                if let Some(cb) = self.custom_handlers.get_mut(&name) {
                    cb(&mut self.scene);
                } else {
                    println!("[xiaraui] unbound dev_decide action '{name}'");
                }
                false
            }
            _ => false,
        }
    }

    fn handle_input(&mut self, event: InputEvent) -> InputResult {
        let mut res = InputResult::default();
        match event {
            InputEvent::PointerMotion { dx, dy, .. } => {
                self.scene.move_mouse_delta(dx, dy);
                if !self.scene.is_dragging_or_resizing() {
                    if let Some((cid, sx, sy)) =
                        self.scene.hit_test_client_content(self.scene.mouse.x, self.scene.mouse.y)
                    {
                        res.forward_client_id = cid;
                        res.surface_x = sx;
                        res.surface_y = sy;
                    }
                }
            }
            InputEvent::PointerMotionAbs { x, y, .. } => {
                let px = (x * self.scene.width as f64).round() as i32;
                let py = (y * self.scene.height as f64).round() as i32;
                self.scene.move_mouse(px, py);
                if !self.scene.is_dragging_or_resizing() {
                    if let Some((cid, sx, sy)) =
                        self.scene.hit_test_client_content(self.scene.mouse.x, self.scene.mouse.y)
                    {
                        res.forward_client_id = cid;
                        res.surface_x = sx;
                        res.surface_y = sy;
                    }
                }
            }
            InputEvent::PointerButton {
                button, pressed, ..
            } => {
                let (mx, my) = (self.scene.mouse.x, self.scene.mouse.y);
                if !pressed {
                    self.scene.mouse_up();
                    if let Some(cid) = self.pointer_down_client.take() {
                        if let Some((_, sx, sy)) = self.scene.hit_test_client_content(mx, my) {
                            res.forward_client_id = cid;
                            res.surface_x = sx;
                            res.surface_y = sy;
                        } else {
                            res.forward_client_id = cid;
                            res.surface_x = 0.0;
                            res.surface_y = 0.0;
                        }
                    }
                } else {
                    match button {
                        272 => {
                            let hit_client = self.scene.hit_test_client_content(mx, my);
                            let action = self.scene.left_click();
                            if self
                                .scene
                                .menu
                                .apps_menu
                                .as_ref()
                                .is_some_and(|m| m.visible)
                            {
                                self.refresh_discovered_apps();
                            }
                            res.should_stop = self.dispatch_action_result(action);
                            if !res.should_stop && !self.scene.is_dragging_or_resizing() {
                                if let Some((cid, sx, sy)) = hit_client {
                                    // Forward click only if it landed inside the active client window content.
                                    if self.scene.focused_client == Some(cid) {
                                        self.pointer_down_client = Some(cid);
                                        res.forward_client_id = cid;
                                        res.surface_x = sx;
                                        res.surface_y = sy;
                                    }
                                }
                            }
                        }
                        273 => {
                            if let Some((cid, sx, sy)) = self.scene.hit_test_client_content(mx, my) {
                                self.scene.focused_client = Some(cid);
                                self.pointer_down_client = Some(cid);
                                res.forward_client_id = cid;
                                res.surface_x = sx;
                                res.surface_y = sy;
                            } else {
                                let action = self.scene.right_click();
                                res.should_stop = self.dispatch_action_result(action);
                            }
                        }
                        other => {
                            if let Some((cid, sx, sy)) = self.scene.hit_test_client_content(mx, my) {
                                let _ = other;
                                self.pointer_down_client = Some(cid);
                                res.forward_client_id = cid;
                                res.surface_x = sx;
                                res.surface_y = sy;
                            }
                        }
                    }
                }
            }
            InputEvent::PointerAxis { .. } => {
                if let Some((cid, sx, sy)) =
                    self.scene.hit_test_client_content(self.scene.mouse.x, self.scene.mouse.y)
                {
                    res.forward_client_id = cid;
                    res.surface_x = sx;
                    res.surface_y = sy;
                }
            }
            InputEvent::Key {
                keysym,
                pressed,
                modifiers,
                ..
            } => {
                const MOD_CTRL: u32 = 1 << 2;
                const MOD_ALT: u32 = 1 << 3;
                if pressed {
                    match keysym {
                        0xffc7 => {
                            self.scene.toggle_theme();
                            println!("[xiaraui] theme -> {}", self.scene.active_theme);
                            res.focused_client_id = self.scene.focused_client.unwrap_or(0);
                            return res;
                        }
                        0xffc8 => {
                            self.scene.cycle_shader();
                            println!("[xiaraui] shader mode -> {}", self.scene.shader_mode);
                            res.focused_client_id = self.scene.focused_client.unwrap_or(0);
                            return res;
                        }
                        0xffc9 => {
                            self.scene.toggle_scm_debug();
                            println!("[xiaraui] SCM debug overlay -> {}", self.scene.scm_debug);
                            res.focused_client_id = self.scene.focused_client.unwrap_or(0);
                            return res;
                        }
                        0x71 | 0x51 if (modifiers & (MOD_CTRL | MOD_ALT)) != 0 => {
                            res.should_stop = true;
                            return res;
                        }
                        _ => {}
                    }
                }

                // Route keys to focused XiaraOS input box first.
                if self.scene.focused_input.is_some() {
                    if pressed {
                        self.scene.handle_key_for_input(keysym);
                    }
                } else if let Some(cid) = self.scene.focused_client {
                    // Forward keyboard input (both press & release) to focused Wayland app.
                    res.forward_client_id = cid;
                } else if pressed && keysym == 0xff1b {
                    self.scene.close_all_menus();
                }
            }
        }

        res.focused_client_id = self.scene.focused_client.unwrap_or(0);
        res.close_client_id = self.pending_close_client.take().unwrap_or(0);
        res.req_resolution = self.pending_resolution.take();
        res
    }
}

fn infer_icon_kind(icon: &str, name: &str, categories: &str) -> String {
    let haystack = format!("{} {} {}", icon, name, categories).to_lowercase();
    if haystack.contains("vscode") || haystack.contains("code-oss") || haystack.contains("code - oss") {
        "code".to_string()
    } else if haystack.contains("firefox") || haystack.contains("browser") || haystack.contains("webbrowser") {
        "browser".to_string()
    } else if haystack.contains("terminal") || haystack.contains("konsole") || haystack.contains("alacritty") || haystack.contains("kitty") {
        "terminal".to_string()
    } else if haystack.contains("thunar") || haystack.contains("filemanager") || haystack.contains("nautilus") || haystack.contains("dolphin") {
        "files".to_string()
    } else if haystack.contains("calc") {
        "calculator".to_string()
    } else if haystack.contains("ristretto") || haystack.contains("image") || haystack.contains("photo") || haystack.contains("graphics") {
        "image".to_string()
    } else if haystack.contains("game") {
        "game".to_string()
    } else if haystack.contains("audio") || haystack.contains("video") || haystack.contains("media") || haystack.contains("vlc") || haystack.contains("mpv") {
        "media".to_string()
    } else if haystack.contains("editor") || haystack.contains("ide") || haystack.contains("development") || haystack.contains("geany") {
        "editor".to_string()
    } else if haystack.contains("monitor") || haystack.contains("htop") || haystack.contains("btop") {
        "monitor".to_string()
    } else if haystack.contains("paint") || haystack.contains("gimp") || haystack.contains("krita") {
        "paint".to_string()
    } else {
        "app".to_string()
    }
}

fn parse_desktop_exec(exec: &str) -> Vec<String> {
    let mut args = Vec::new();
    let mut cur = String::new();
    let mut quote: Option<char> = None;
    let mut chars = exec.chars().peekable();
    while let Some(ch) = chars.next() {
        match quote {
            Some(q) if ch == q => {
                quote = None;
            }
            Some(_) => {
                if ch == '\\' {
                    if let Some(next) = chars.next() {
                        cur.push(next);
                    }
                } else {
                    cur.push(ch);
                }
            }
            None => match ch {
                '"' | '\'' => quote = Some(ch),
                c if c.is_whitespace() => {
                    if !cur.is_empty() {
                        args.push(std::mem::take(&mut cur));
                    }
                }
                '\\' => {
                    if let Some(next) = chars.next() {
                        cur.push(next);
                    }
                }
                _ => cur.push(ch),
            },
        }
    }
    if !cur.is_empty() {
        args.push(cur);
    }
    args.retain(|tok| {
        !matches!(
            tok.as_str(),
            "%f" | "%F" | "%u" | "%U" | "%i" | "%c" | "%k" | "%d" | "%D" | "%n" | "%N" | "%v" | "%m"
        )
    });
    args
}

fn is_skipped_desktop_stem(stem: &str) -> bool {
    let s = stem.to_lowercase();
    if s.ends_with("-url-handler") {
        return true;
    }
    if s.starts_with("xdg-desktop-portal")
        || s.starts_with("geoclue")
        || s.starts_with("panel-")
        || s.starts_with("avahi-")
    {
        return true;
    }
    matches!(
        s.as_str(),
        "firefox"
            | "org.mozilla.firefox"
            | "thunar"
            | "thunar-bulk-rename"
            | "thunar-settings"
            | "geany"
            | "foot"
            | "foot-server"
            | "footclient"
            | "htop"
            | "galculator"
            | "ristretto"
            | "org.xfce.ristretto"
            | "qemu"
            | "xterm"
            | "bssh"
            | "bvnc"
            | "qv4l2"
            | "qvidcap"
            | "lstopo"
    )
}

fn scan_desktop_apps() -> Vec<DesktopAppEntry> {
    let mut dirs = vec![
        PathBuf::from("/usr/share/applications"),
        PathBuf::from("/usr/local/share/applications"),
        PathBuf::from("/var/lib/flatpak/exports/share/applications"),
    ];
    if let Ok(home) = env::var("HOME") {
        if !home.is_empty() {
            dirs.push(PathBuf::from(format!("{home}/.local/share/applications")));
            dirs.push(PathBuf::from(format!(
                "{home}/.local/share/flatpak/exports/share/applications"
            )));
        }
    }

    let mut seen_names = HashSet::new();
    let mut entries = Vec::new();
    for dir in dirs {
        let Ok(read) = fs::read_dir(&dir) else {
            continue;
        };
        for item in read.flatten() {
            let path = item.path();
            if path.extension().and_then(|e| e.to_str()) != Some("desktop") {
                continue;
            }
            let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            if is_skipped_desktop_stem(stem) {
                continue;
            }
            let Ok(content) = fs::read_to_string(&path) else {
                continue;
            };
            let mut in_entry = false;
            let mut app_type = String::new();
            let mut name = String::new();
            let mut exec = String::new();
            let mut icon = String::new();
            let mut categories = String::new();
            let mut no_display = false;
            let mut hidden = false;
            let mut terminal = false;

            for raw in content.lines() {
                let line = raw.trim();
                if line.is_empty() || line.starts_with('#') {
                    continue;
                }
                if line.starts_with('[') && line.ends_with(']') {
                    if in_entry {
                        break;
                    }
                    in_entry = line == "[Desktop Entry]";
                    continue;
                }
                if !in_entry {
                    continue;
                }
                if let Some((k, v)) = line.split_once('=') {
                    let key = k.trim();
                    let val = v.trim();
                    match key {
                        "Type" => app_type = val.to_string(),
                        "Name" if name.is_empty() => name = val.to_string(),
                        "Exec" if exec.is_empty() => exec = val.to_string(),
                        "Icon" if icon.is_empty() => icon = val.to_string(),
                        "Categories" => categories = val.to_string(),
                        "NoDisplay" => no_display = val.eq_ignore_ascii_case("true"),
                        "Hidden" => hidden = val.eq_ignore_ascii_case("true"),
                        "Terminal" => terminal = val.eq_ignore_ascii_case("true"),
                        _ => {}
                    }
                }
            }

            if app_type != "Application" || no_display || hidden || name.is_empty() || exec.is_empty() {
                continue;
            }
            let norm_name = name.to_lowercase();
            if !seen_names.insert(norm_name) {
                continue;
            }
            let icon_kind = infer_icon_kind(&icon, &name, &categories);
            entries.push(DesktopAppEntry {
                id: stem.to_string(),
                name,
                exec,
                icon_kind,
                terminal,
            });
        }
    }
    entries.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    entries
}

fn resolve_ui_dir() -> PathBuf {
    if let Ok(p) = env::var("XIARA_UI_DIR") {
        let pb = PathBuf::from(p);
        if pb.is_dir() {
            return pb;
        }
    }
    let local = PathBuf::from("ui");
    if local.is_dir() {
        return local;
    }
    PathBuf::from("/etc/xiaraui")
}

fn collect_mtimes(dir: &Path) -> HashMap<PathBuf, SystemTime> {
    let mut map = HashMap::new();
    if let Ok(entries) = fs::read_dir(dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.extension().and_then(|e| e.to_str()) == Some("xiaraui") {
                if let Ok(meta) = entry.metadata() {
                    if let Ok(mt) = meta.modified() {
                        map.insert(p, mt);
                    }
                }
            }
        }
    }
    map
}

fn write_ppm(path: &Path, rgba: &[u8], width: usize, height: usize) -> std::io::Result<()> {
    let mut data = Vec::with_capacity(width * height * 3 + 64);
    let header = format!("P6\n{width} {height}\n255\n");
    data.extend_from_slice(header.as_bytes());
    for chunk in rgba.chunks_exact(4) {
        data.push(chunk[0]);
        data.push(chunk[1]);
        data.push(chunk[2]);
    }
    fs::write(path, data)
}

impl DisplayHandler for AppState {
    fn on_frame(&mut self, width: usize, height: usize) -> FrameResult<'_> {
        self.render_frame(width, height)
    }

    fn on_input(&mut self, event: InputEvent) -> InputResult {
        self.handle_input(event)
    }

    fn on_client(&mut self, event: ClientEvent) {
        match event {
            ClientEvent::SocketReady(sock) => {
                println!("[xiaraui] Wayland apps can connect via WAYLAND_DISPLAY={sock}");
                self.wayland_socket = Some(sock);
            }
            ClientEvent::Mapped {
                client_id,
                title,
                width,
                height,
            } => {
                println!(
                    "[xiaraui] embedding external Wayland window #{client_id}: \"{title}\" ({width}x{height})"
                );
                let _ = std::io::stdout().flush();
                self.mapped_clients_seen += 1;
                if self.expected_clients > 0 && self.mapped_clients_seen >= self.expected_clients {
                    self.mapped_at_frame = Some(self.frame_count);
                }
                self.loading_until = None;
                self.scene.set_loading_bg(false);
                self.scene.add_client_window(client_id, title, width, height);
            }
            ClientEvent::TitleChanged { client_id, title } => {
                self.scene.update_client_title(client_id, title);
            }
            ClientEvent::Unmapped { client_id } => {
                println!("[xiaraui] external Wayland window #{client_id} closed");
                self.scene.remove_client_window(client_id);
                if self.pointer_down_client == Some(client_id) {
                    self.pointer_down_client = None;
                }
            }
        }
    }
}

fn main() {
    println!("[xiaraui] starting XiaraOS UI compositor (LLR + SCM + Vulkan + wlroots)");
    let mut state = match AppState::new(1280, 720) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("[xiaraui] fatal init error: {e}");
            std::process::exit(1);
        }
    };

    let rc = xiara_display::run_display(&mut state);
    state.cleanup_children();
    if let Err(e) = rc {
        eprintln!("[xiaraui] display error: {e}");
        std::process::exit(1);
    }
    println!("[xiaraui] exited cleanly after {} frames", state.frame_count);
    if state.exit_code != 0 {
        std::process::exit(state.exit_code);
    }
}
