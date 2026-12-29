fn main() {
    println!("cargo:rerun-if-changed=../../assets/lumen-arch.ico");
    #[cfg(windows)]
    {
        let mut r = winresource::WindowsResource::new();
        r.set_icon("../../assets/lumen-arch.ico");
        r.set("ProductName", "Lumen Arch");
        r.set("FileDescription", "Lumen Arch – Pläne öffnen und messen");
        r.set("LegalCopyright", "MIT");
        r.compile().expect("Symbol und Versionsangaben einbetten");
    }
}
