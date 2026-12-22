//! Embeds the application icon and description into the Windows executable so Explorer, the
//! taskbar and Alt-Tab show them instead of the default Rust icon.

fn main() {
    println!("cargo:rerun-if-changed=assets/app.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let mut resource = winresource::WindowsResource::new();
    resource.set_icon("assets/app.ico");
    resource.set("ProductName", "Theme Switcher");
    resource.set("FileDescription", "Theme Switcher");
    resource.set("OriginalFilename", "win-theme-switcher.exe");
    resource.set("CompanyName", "The Shop");
    resource.set("LegalCopyright", "Copyright (c) 2026 The Shop");
    if let Err(err) = resource.compile() {
        panic!(
            "failed to embed the Windows icon resource; is the Windows SDK (rc.exe) installed with the MSVC build tools? {err}"
        );
    }
}
