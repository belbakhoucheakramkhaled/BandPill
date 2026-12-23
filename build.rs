fn main() {
    println!("cargo:rerun-if-changed=app.ico");
    #[cfg(windows)]
    {
        let mut res = winres::WindowsResource::new();
        res.set_icon("app.ico");
        res.set("ProductName", "BandPill");
        res.set(
            "FileDescription",
            "BandPill - Windows 11 Bandwidth Tracker & Anti-Leak Shield",
        );
        res.set("LegalCopyright", "Copyright (c) 2026");
        res.set("OriginalFilename", "BandPill.exe");
        res.compile().expect("Failed to embed Windows resources");
    }
}
