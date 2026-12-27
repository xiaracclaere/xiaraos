fn main() {
    println!("cargo:rerun-if-changed=csrc/wlr_bridge.h");
    println!("cargo:rerun-if-changed=csrc/wlr_bridge.c");

    let wlroots_candidates = ["wlroots-0.20", "wlroots-0.19", "wlroots-0.18", "wlroots"];
    let mut wlroots_lib = None;
    for name in wlroots_candidates {
        if let Ok(lib) = pkg_config::Config::new().probe(name) {
            wlroots_lib = Some(lib);
            break;
        }
    }
    let wlroots = wlroots_lib.expect("wlroots development package not found via pkg-config");
    let wayland = pkg_config::probe_library("wayland-server")
        .expect("wayland-server development package not found");
    let pixman = pkg_config::probe_library("pixman-1")
        .expect("pixman-1 development package not found");
    let xkb = pkg_config::probe_library("xkbcommon")
        .expect("xkbcommon development package not found");
    let drm = pkg_config::probe_library("libdrm")
        .expect("libdrm development package not found");

    let mut build = cc::Build::new();
    build.file("csrc/wlr_bridge.c");
    build.include("csrc");
    build.define("WLR_USE_UNSTABLE", None);
    build.flag_if_supported("-std=c11");
    build.flag_if_supported("-Wno-unused-parameter");

    for lib in [&wlroots, &wayland, &pixman, &xkb, &drm] {
        for inc in &lib.include_paths {
            build.include(inc);
        }
    }

    build.compile("xiara_wlr_bridge");
}
