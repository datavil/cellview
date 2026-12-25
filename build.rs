//! Puts the icon into the Windows executable, for Explorer and the taskbar.

fn main() {
    println!("cargo:rerun-if-changed=assets/cellview.ico");
    #[cfg(windows)]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/cellview.ico");
        res.compile().expect("embedding the icon");
    }
}
