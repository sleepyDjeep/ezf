//! Embed the app icon and version info in the Windows exe, so Explorer,
//! the taskbar, and the file properties show EZF instead of the bare exe.

fn main() {
    println!("cargo:rerun-if-changed=assets/logo.ico");
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let mut resource = winresource::WindowsResource::new();
    resource
        .set_icon("assets/logo.ico")
        .set("ProductName", "EZF")
        .set("FileDescription", "EZF (EZFrontend)")
        .set("OriginalFilename", "ezf.exe")
        .set("InternalName", "ezf");
    if let Err(err) = resource.compile() {
        panic!("could not embed the Windows icon and version: {err}");
    }
}
