fn main() {
    println!("cargo:rerun-if-changed=res/app.rc");
    println!("cargo:rerun-if-changed=res/app.manifest");
    println!("cargo:rerun-if-changed=res/icon.ico");
    // Symbol, Manifest und Dateiinfos in die .exe einbetten (nur beim Bauen für Windows)
    embed_resource::compile("res/app.rc", embed_resource::NONE)
        .manifest_optional()
        .unwrap();
}
