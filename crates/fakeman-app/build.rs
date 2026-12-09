//! Embeds the app icon and version information in the Windows executable.

fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    #[cfg(windows)]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut resource = winresource::WindowsResource::new();
        resource
            .set_icon("assets/icon.ico")
            .set("ProductName", "fakeman")
            .set("FileDescription", "fakeman");
        if let Err(err) = resource.compile() {
            panic!("could not embed the Windows icon: {err}");
        }
    }
}
