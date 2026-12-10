fn main() {
    println!("cargo:rerun-if-changed=src/platform/macos_open.m");
    println!("cargo:rerun-if-env-changed=VELOPAD_VERSION");

    let app_version = std::env::var("VELOPAD_VERSION")
        .ok()
        .map(|s| s.trim().trim_start_matches('v').to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| env!("CARGO_PKG_VERSION").to_string());
    println!("cargo:rustc-env=VELOPAD_APP_VERSION={}", app_version);

    let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if target_os == "macos" {
        cc::Build::new()
            .file("src/platform/macos_open.m")
            .flag("-fobjc-arc")
            .flag("-Wno-deprecated-declarations")
            .compile("macos_open");

        println!("cargo:rustc-link-lib=framework=Cocoa");
        println!("cargo:rustc-link-lib=framework=Foundation");
        println!("cargo:rustc-link-lib=framework=AppKit");
        println!("cargo:rustc-link-lib=framework=CoreServices");
    }
}
