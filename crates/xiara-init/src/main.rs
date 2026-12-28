use std::ffi::CString;
use std::fs;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::Duration;

fn mount_fs(source: &str, target: &str, fstype: &str, flags: libc::c_ulong, data: Option<&str>) -> bool {
    let _ = fs::create_dir_all(target);
    let src = CString::new(source).unwrap();
    let tgt = CString::new(target).unwrap();
    let ft = CString::new(fstype).unwrap();
    let data_c = data.map(|d| CString::new(d).unwrap());
    let data_ptr = data_c
        .as_ref()
        .map(|c| c.as_ptr() as *const libc::c_void)
        .unwrap_or(std::ptr::null());
    let rc = unsafe { libc::mount(src.as_ptr(), tgt.as_ptr(), ft.as_ptr(), flags, data_ptr) };
    if rc != 0 {
        let err = std::io::Error::last_os_error();
        if err.raw_os_error() != Some(libc::EBUSY) {
            eprintln!("[xiara-init] mount {target} ({fstype}) warning: {err}");
            return false;
        }
    }
    true
}

fn mount_move(from: &str, to: &str) {
    let _ = fs::create_dir_all(to);
    let src = CString::new(from).unwrap();
    let tgt = CString::new(to).unwrap();
    let rc = unsafe { libc::mount(src.as_ptr(), tgt.as_ptr(), std::ptr::null(), libc::MS_MOVE, std::ptr::null()) };
    if rc != 0 {
        eprintln!(
            "[xiara-init] mount --move {from} {to} warning: {}",
            std::io::Error::last_os_error()
        );
    }
}

fn mount_bind(from: &str, to: &str) {
    let _ = fs::create_dir_all(to);
    let src = CString::new(from).unwrap();
    let tgt = CString::new(to).unwrap();
    let rc = unsafe {
        libc::mount(
            src.as_ptr(),
            tgt.as_ptr(),
            std::ptr::null(),
            libc::MS_BIND | libc::MS_REC,
            std::ptr::null(),
        )
    };
    if rc != 0 {
        eprintln!(
            "[xiara-init] mount --bind {from} {to} warning: {}",
            std::io::Error::last_os_error()
        );
    }
}

fn mount_apps_and_switch_root() {
    let dev = Path::new("/dev/vda");
    let mut found = false;
    for _ in 0..30 {
        if dev.exists() {
            found = true;
            break;
        }
        thread::sleep(Duration::from_millis(50));
    }
    if !found {
        return;
    }

    if !mount_fs("/dev/vda", "/apps", "ext4", libc::MS_RDONLY, None) {
        return;
    }

    // Optionally mount persistent writable ext4 data disk /dev/vdb at /data
    let data_dev = Path::new("/dev/vdb");
    let mut data_mounted = false;
    for _ in 0..10 {
        if data_dev.exists() {
            if mount_fs("/dev/vdb", "/data", "ext4", 0, None) {
                data_mounted = true;
            }
            break;
        }
        thread::sleep(Duration::from_millis(50));
    }

    // Create real tmpfs root so bubblewrap's pivot_root() works and overlayfs merges /apps cleanly.
    if !mount_fs("tmpfs", "/newroot", "tmpfs", 0, None) {
        return;
    }
    for d in [
        "/newroot/proc",
        "/newroot/sys",
        "/newroot/dev",
        "/newroot/run",
        "/newroot/tmp",
        "/newroot/bin",
        "/newroot/usr",
        "/newroot/lib64",
        "/newroot/etc",
        "/newroot/var",
        "/newroot/apps",
    ] {
        let _ = fs::create_dir_all(d);
    }

    let (usr_upper, usr_work, lib64_upper, lib64_work, etc_upper, etc_work) = if data_mounted {
        let _ = fs::create_dir_all("/newroot/data");
        for d in [
            "/data/usr_upper",
            "/data/usr_work",
            "/data/lib64_upper",
            "/data/lib64_work",
            "/data/etc_upper",
            "/data/etc_work",
            "/data/var",
            "/data/var/lib/pacman",
            "/data/var/cache/pacman/pkg",
            "/data/var/lib/flatpak",
            "/data/var/log",
            "/data/var/tmp",
        ] {
            let _ = fs::create_dir_all(d);
        }
        mount_bind("/data/var", "/newroot/var");
        println!("[xiara-init] using persistent /dev/vdb (/data) for writable overlay and /var");
        (
            "/data/usr_upper",
            "/data/usr_work",
            "/data/lib64_upper",
            "/data/lib64_work",
            "/data/etc_upper",
            "/data/etc_work",
        )
    } else {
        for d in [
            "/newroot/var/lib/pacman",
            "/newroot/var/cache/pacman/pkg",
            "/newroot/var/lib/flatpak",
            "/newroot/var/log",
            "/newroot/var/tmp",
            "/newroot/.ovl/usr_upper",
            "/newroot/.ovl/usr_work",
            "/newroot/.ovl/lib64_upper",
            "/newroot/.ovl/lib64_work",
            "/newroot/.ovl/etc_upper",
            "/newroot/.ovl/etc_work",
        ] {
            let _ = fs::create_dir_all(d);
        }
        (
            "/newroot/.ovl/usr_upper",
            "/newroot/.ovl/usr_work",
            "/newroot/.ovl/lib64_upper",
            "/newroot/.ovl/lib64_work",
            "/newroot/.ovl/etc_upper",
            "/newroot/.ovl/etc_work",
        )
    };

    let usr_opts = format!("lowerdir=/usr:/apps/usr,upperdir={usr_upper},workdir={usr_work}");
    let ok_usr = mount_fs("overlay", "/newroot/usr", "overlay", 0, Some(&usr_opts));
    let lib64_opts = if Path::new("/apps/lib64").is_dir() {
        format!("lowerdir=/lib64:/apps/usr/lib64:/apps/lib64,upperdir={lib64_upper},workdir={lib64_work}")
    } else {
        format!("lowerdir=/lib64:/apps/usr/lib64,upperdir={lib64_upper},workdir={lib64_work}")
    };
    let ok_lib64 = mount_fs("overlay", "/newroot/lib64", "overlay", 0, Some(&lib64_opts));
    let etc_opts = format!("lowerdir=/etc:/apps/etc,upperdir={etc_upper},workdir={etc_work}");
    let ok_etc = mount_fs("overlay", "/newroot/etc", "overlay", 0, Some(&etc_opts));
    if !ok_usr || !ok_lib64 || !ok_etc {
        eprintln!("[xiara-init] overlayfs setup failed; continuing on initramfs");
        return;
    }

    mount_bind("/bin", "/newroot/bin");
    mount_move("/proc", "/newroot/proc");
    mount_move("/sys", "/newroot/sys");
    mount_move("/dev", "/newroot/dev");
    mount_move("/run", "/newroot/run");
    mount_move("/tmp", "/newroot/tmp");
    mount_move("/apps", "/newroot/apps");
    if data_mounted {
        mount_move("/data", "/newroot/data");
    }

    if let Err(e) = std::env::set_current_dir("/newroot") {
        eprintln!("[xiara-init] chdir /newroot failed: {e}");
        return;
    }
    let dot = CString::new(".").unwrap();
    let slash = CString::new("/").unwrap();
    let rc_move = unsafe {
        libc::mount(
            dot.as_ptr(),
            slash.as_ptr(),
            std::ptr::null(),
            libc::MS_MOVE,
            std::ptr::null(),
        )
    };
    if rc_move != 0 {
        eprintln!(
            "[xiara-init] switch_root MS_MOVE failed: {}",
            std::io::Error::last_os_error()
        );
        return;
    }
    let rc_chroot = unsafe { libc::chroot(dot.as_ptr()) };
    if rc_chroot != 0 {
        eprintln!(
            "[xiara-init] switch_root chroot failed: {}",
            std::io::Error::last_os_error()
        );
        return;
    }
    let _ = std::env::set_current_dir("/");
    if Path::new("/usr/bin/bash").exists() {
        if fs::symlink_metadata("/bin/sh").is_err() {
            let _ = std::os::unix::fs::symlink("/usr/bin/bash", "/bin/sh");
        }
        if fs::symlink_metadata("/bin/bash").is_err() {
            let _ = std::os::unix::fs::symlink("/usr/bin/bash", "/bin/bash");
        }
    }
    if fs::symlink_metadata("/etc/mtab").is_err() {
        let _ = std::os::unix::fs::symlink("/proc/self/mounts", "/etc/mtab");
    }
    if fs::symlink_metadata("/lib").is_err() {
        let _ = std::os::unix::fs::symlink("/usr/lib", "/lib");
    }
    println!("[xiara-init] switched root with /apps overlay mounted");
}

fn parse_cmdline_kv(key: &str) -> Option<String> {
    let cmdline = fs::read_to_string("/proc/cmdline").ok()?;
    let prefix = format!("{key}=");
    for tok in cmdline.split_whitespace() {
        if let Some(val) = tok.strip_prefix(&prefix) {
            return Some(val.to_string());
        }
    }
    None
}

fn start_seatd() -> Option<Child> {
    let seatd_path = Path::new("/bin/seatd");
    if !seatd_path.exists() {
        eprintln!("[xiara-init] /bin/seatd not found, continuing without seatd");
        return None;
    }
    match Command::new(seatd_path)
        .args(["-u", "root", "-g", "root"])
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .spawn()
    {
        Ok(child) => {
            for _ in 0..50 {
                if Path::new("/run/seatd.sock").exists() {
                    break;
                }
                thread::sleep(Duration::from_millis(50));
            }
            Some(child)
        }
        Err(e) => {
            eprintln!("[xiara-init] failed to launch seatd: {e}");
            None
        }
    }
}

fn wait_for_drm_card() {
    for _ in 0..60 {
        if Path::new("/dev/dri/card0").exists() || Path::new("/dev/dri/card1").exists() {
            println!("[xiara-init] DRM device detected in /dev/dri");
            return;
        }
        thread::sleep(Duration::from_millis(50));
    }
    eprintln!("[xiara-init] warning: /dev/dri/card0 not found after timeout");
}

fn power_off() -> ! {
    println!("[xiara-init] syncing and powering off XiaraOS...");
    unsafe {
        libc::sync();
        libc::reboot(libc::LINUX_REBOOT_CMD_POWER_OFF);
    }
    loop {
        thread::sleep(Duration::from_secs(1));
    }
}

fn reboot_system() -> ! {
    println!("[xiara-init] syncing and restarting XiaraOS...");
    unsafe {
        libc::sync();
        libc::reboot(libc::LINUX_REBOOT_CMD_RESTART);
    }
    loop {
        thread::sleep(Duration::from_secs(1));
    }
}

fn main() {
    println!("=== XiaraOS booting (PID 1) ===");

    mount_fs("proc", "/proc", "proc", 0, None);
    mount_fs("sysfs", "/sys", "sysfs", 0, None);
    mount_fs("devtmpfs", "/dev", "devtmpfs", 0, None);
    let _ = fs::create_dir_all("/dev/pts");
    mount_fs("devpts", "/dev/pts", "devpts", 0, Some("gid=5,mode=620,ptmxmode=666"));
    let _ = fs::create_dir_all("/dev/shm");
    mount_fs("tmpfs", "/dev/shm", "tmpfs", 0, None);
    mount_fs("tmpfs", "/run", "tmpfs", 0, None);
    mount_fs("tmpfs", "/tmp", "tmpfs", 0, None);
    let _ = fs::create_dir_all("/tmp/cache");
    let _ = fs::create_dir_all("/tmp/home");
    let _ = fs::create_dir_all("/tmp/home/.config/gtk-3.0");
    let _ = fs::create_dir_all("/tmp/home/.config/gtk-4.0");
    let _ = fs::create_dir_all("/tmp/home/.vscode/User");
    let _ = fs::create_dir_all("/tmp/home/.config/Code - OSS/User");
    let _ = fs::write(
        "/tmp/home/Welcome.txt",
        "Welcome to XiaraOS!\n\n\
Try opening this file in Geany, browsing /tmp/home in Thunar,\n\
or launching Foot Terminal and htop from the Apps menu.\n",
    );
    let _ = fs::write(
        "/tmp/home/.config/code-flags.conf",
        "--no-sandbox\n\
--user-data-dir=/tmp/home/.vscode\n\
--ozone-platform=wayland\n\
--enable-features=UseOzonePlatform\n\
--disable-gpu-sandbox\n\
--disable-gpu\n",
    );
    let vscode_settings = "{\n\
  \"window.titleBarStyle\": \"native\",\n\
  \"window.customTitleBarVisibility\": \"never\",\n\
  \"window.dialogStyle\": \"native\"\n\
}\n";
    for sp in [
        "/tmp/home/.vscode/User/settings.json",
        "/tmp/home/.config/Code - OSS/User/settings.json",
    ] {
        if !Path::new(sp).exists() {
            let _ = fs::write(sp, vscode_settings);
        }
    }
    let gtk_settings = "[Settings]\n\
gtk-decoration-layout=:\n\
gtk-dialogs-use-header=0\n";
    let gtk_css = "button.titlebutton,\n\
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
        let _ = fs::write(format!("/tmp/home/.config/{sub}/settings.ini"), gtk_settings);
        let _ = fs::write(format!("/tmp/home/.config/{sub}/gtk.css"), gtk_css);
    }

    mount_apps_and_switch_root();

    let max_frames = parse_cmdline_kv("XIARA_MAX_FRAMES")
        .or_else(|| std::env::var("XIARA_MAX_FRAMES").ok());
    let should_poweroff = parse_cmdline_kv("XIARA_POWEROFF").as_deref() == Some("1")
        || std::env::var("XIARA_POWEROFF").as_deref() == Ok("1");
    let auto_launch = parse_cmdline_kv("XIARA_AUTO_LAUNCH")
        .or_else(|| std::env::var("XIARA_AUTO_LAUNCH").ok());
    let stop_on_client_map = parse_cmdline_kv("XIARA_STOP_ON_CLIENT_MAP")
        .or_else(|| std::env::var("XIARA_STOP_ON_CLIENT_MAP").ok());

    let mut seatd = start_seatd();
    wait_for_drm_card();

    let mut cmd = Command::new("/bin/xiaraui");
    cmd.env("XDG_RUNTIME_DIR", "/run")
        .env("SEATD_SOCK", "/run/seatd.sock")
        .env("XIARA_UI_DIR", "/etc/xiaraui")
        .env("WLR_BACKENDS", "drm")
        .env("XIARA_EVDEV_INPUT", "1")
        .env("WLR_RENDERER", "pixman")
        .env("LD_LIBRARY_PATH", "/usr/lib64:/lib64:/usr/lib")
        .env("PATH", "/usr/local/bin:/usr/bin:/bin")
        .env("SSL_CERT_FILE", "/etc/pki/ca-trust/extracted/pem/tls-ca-bundle.pem")
        .env("XDG_CONFIG_HOME", "/tmp/home/.config")
        .env("GTK_CSD", "0")
        .env("QT_WAYLAND_DISABLE_WINDOWDECORATION", "1")
        .env("SDL_VIDEO_WAYLAND_ALLOW_LIBDECOR", "0")
        .env("ELECTRON_OZONE_PLATFORM_HINT", "wayland")
        .env("SHELL", "/usr/bin/bash")
        .env("TERMINFO", "/usr/share/terminfo")
        .env("TERM", "foot")
        .env("LANG", "C.UTF-8")
        .env("PS1", "xiara@XiaraOS:\\w$ ")
        .env("HOME", "/tmp/home")
        .env("TMPDIR", "/tmp")
        .env("XDG_CACHE_HOME", "/tmp/cache")
        .env("XDG_DATA_DIRS", "/usr/share")
        .env("FONTCONFIG_PATH", "/etc/fonts")
        .env("GCONV_PATH", "/usr/lib64/gconv")
        .env("GIO_MODULE_DIR", "/usr/lib64/gio/modules")
        .env(
            "GDK_PIXBUF_MODULE_FILE",
            "/usr/lib64/gdk-pixbuf-2.0/2.10.0/loaders.cache",
        )
        .env("XIARA_OS_STANDALONE", "1")
        .env(
            "VK_ICD_FILENAMES",
            "/usr/share/vulkan/icd.d/virtio_icd.x86_64.json:/usr/share/vulkan/icd.d/lvp_icd.x86_64.json",
        )
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit());

    if let Some(n) = max_frames {
        cmd.env("XIARA_MAX_FRAMES", n);
    }
    if let Some(app) = auto_launch {
        cmd.env("XIARA_AUTO_LAUNCH", app);
    }
    if let Some(v) = stop_on_client_map {
        cmd.env("XIARA_STOP_ON_CLIENT_MAP", v);
    }

    println!("[xiara-init] launching /bin/xiaraui ...");
    let exit_code = match cmd.status() {
        Ok(status) => {
            println!("[xiara-init] xiaraui exited with {status}");
            status.code().unwrap_or(0)
        }
        Err(e) => {
            eprintln!("[xiara-init] failed to start /bin/xiaraui: {e}");
            1
        }
    };

    if let Some(ref mut child) = seatd {
        let _ = child.kill();
        let _ = child.wait();
    }

    if exit_code == 43 {
        reboot_system();
    }
    if exit_code == 42 || should_poweroff {
        power_off();
    }

    eprintln!("[xiara-init] XiaraOS halted (idle loop).");
    loop {
        thread::sleep(Duration::from_secs(60));
    }
}
