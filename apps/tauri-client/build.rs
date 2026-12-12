fn main() {
    let os = std::env::var("CARGO_CFG_TARGET_OS").unwrap();
    if matches!(os.as_str(), "macos" | "ios") {
        println!("cargo:rerun-if-changed=apple/Vault.m");
        println!("cargo:rustc-link-lib=framework=Security");
        println!("cargo:rustc-link-lib=framework=WebKit");
        cc::Build::new()
            .file("apple/Vault.m")
            .flag("-fobjc-arc")
            .flag("-fblocks")
            .compile("vault_apple");
    }
    tauri_build::build()
}
