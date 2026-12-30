fn main() {
    slint_build::compile("ui/kitesurf.slint").expect("ui/kitesurf.slint should compile");

    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        // The icon (resource 1, which the tray uses too) and the version.
        let mut resource = winresource::WindowsResource::new();
        resource.set_icon("Kitesurf.ico").set("ProductName", "Kitesurf").set("FileDescription", "Kitesurf");
        resource.compile().expect("the icon and version should be added");
        println!("cargo:rerun-if-changed=Kitesurf.ico");
    }
}
