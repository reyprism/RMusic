fn main() {
    println!("cargo:rerun-if-changed=assets/rmusic.ico");
    println!("cargo:rerun-if-changed=build.rs");
    tauri_winres::WindowsResource::new()
        .set_icon("assets/rmusic.ico")
        .set("ProductName", "RMusic")
        .set("CompanyName", "reyprism")
        .set(
            "LegalCopyright",
            "Copyright RMusic contributors · GPL-3.0-only",
        )
        .set("FileDescription", "RMusic · 音乐播放器")
        .set("OriginalFilename", "rmusic.exe")
        .compile()
        .expect("Windows resource compiler");
}
