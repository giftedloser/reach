// Embed the app icon and version info into reach.exe (native Windows builds).
fn main() {
    println!("cargo:rerun-if-changed=../assets/icon/reach.ico");
    #[cfg(windows)]
    {
        if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
            let mut res = winresource::WindowsResource::new();
            res.set_icon("../assets/icon/reach.ico");
            res.set("ProductName", "Reach");
            res.set("FileDescription", "Reach: the Remote Desktop dock");
            if let Err(e) = res.compile() {
                println!("cargo:warning=could not embed icon: {e}");
            }
        }
    }
}
