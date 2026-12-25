fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    let mut resource = winresource::WindowsResource::new();
    resource.set_icon("assets/icon.ico").set("ProductName", "Skinkiln").set("FileDescription", "Skinkiln");
    resource.compile().expect("the app icon could not be embedded");
}
