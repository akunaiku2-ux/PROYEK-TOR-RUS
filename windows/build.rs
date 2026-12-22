// Embed a multi-resolution app icon + VERSIONINFO into the Windows binary (ADR-0100).
// winresource only does real work on Windows; on other hosts it is a no-op so cross builds are safe.
fn main() {
    let is_windows = std::env::var("TARGET")
        .map(|t| t.contains("windows"))
        .unwrap_or(false);

    if is_windows {
        let mut res = winresource::WindowsResource::new();
        let icon = std::path::Path::new("assets/app.ico");
        if icon.exists() {
            res.set_icon_file(icon.to_str().unwrap());
        }
        res.set(
            "FileDescription",
            "Alirin — torrent, magnet & streaming (pure Rust)",
        );
        res.set("ProductName", "Alirin");
        res.set("LegalCopyright", "Apache-2.0");
        res.set_version_info(winresource::VersionInfo::PRODUCTVERSION, 0x01000000);
        res.set_version_info(winresource::VersionInfo::FILEVERSION, 0x01000000);
        // Ignore failure gracefully (e.g. missing rc toolchain); the binary still builds.
        let _ = res.compile();
    }

    println!("cargo:rerun-if-changed=assets/app.ico");
    println!("cargo:rerun-if-changed=build.rs");
}
