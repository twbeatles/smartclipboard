fn main() {
    println!("cargo:rerun-if-changed=../../smartclipboard.ico");
    // GPUI loads the window icon from resource id 1.
    winresource::WindowsResource::new()
        .set_icon_with_id("../../smartclipboard.ico", "1")
        .set("ProductName", "SmartClipboard Pro")
        .set("FileDescription", "SmartClipboard Pro")
        .compile()
        .expect("embed Windows resources");
}
