fn main() {
    println!("cargo:rerun-if-env-changed=RUSTX_VERSION");
    println!("cargo:rerun-if-changed=assets/rustx.ico");
    println!("cargo:rerun-if-changed=rustx.rc");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let path = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap()).join("rustx.rc");
    let version =
        std::env::var("RUSTX_VERSION").unwrap_or_else(|_| env!("CARGO_PKG_VERSION").to_owned());
    assert!(
        version.split('.').count() == 3 && version.split('.').all(|s| s.parse::<u16>().is_ok())
    );
    let icon = concat!(env!("CARGO_MANIFEST_DIR"), "/assets/rustx.ico").replace('\\', "/");
    std::fs::write(
        &path,
        include_str!("rustx.rc")
            .replace("@ICON@", &icon)
            .replace("@VERSION@", &version)
            .replace("@PARTS@", &format!("{},0", version.replace('.', ","))),
    )
    .unwrap();
    embed_resource::compile(path, embed_resource::NONE)
        .manifest_required()
        .expect("Windows resource");
}
