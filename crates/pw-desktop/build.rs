//! The Windows executable's own icon and version resource.
//!
//! The icon is the same `planeweaver.ico` the desktop entry and the web
//! assets come from. The resource step is decided by the **target**, not the
//! build host, so a Linux cross release reaches it too; on Linux `winresource`
//! uses `llvm-rc`. A non-Windows target compiles this script to the rerun hint
//! alone.

fn main() {
    let icon = "../../assets/icons/planeweaver.ico";
    println!("cargo:rerun-if-changed={icon}");

    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut resource = winresource::WindowsResource::new();
        resource
            .set_icon(icon)
            .set("ProductName", "Planeweaver")
            .set("FileDescription", "Planeweaver")
            .set("OriginalFilename", "planeweaver.exe")
            .set("LegalCopyright", "Apache-2.0")
            .compile()
            .expect("the Windows icon resource");
    }
}
