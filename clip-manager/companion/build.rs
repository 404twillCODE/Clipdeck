fn main() {
    println!("cargo:rerun-if-changed=../app/icons/icon.ico");
    tauri_winres::WindowsResource::new()
        .set_icon("../app/icons/icon.ico")
        .set("ProductName", "SpliceWren Companion")
        .set("FileDescription", "SpliceWren Companion")
        .compile()
        .expect("Embed the companion icon and version information");
}
