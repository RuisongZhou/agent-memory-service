fn main() {
    println!("cargo:rustc-check-cfg=cfg(native_zvec)");
    println!("cargo:rerun-if-env-changed=ZVEC_ROOT");
    if std::env::var("CARGO_CFG_TARGET_OS").unwrap() != "android" {
        return;
    }
    if let Ok(root) = std::env::var("ZVEC_ROOT") {
        println!("cargo:rerun-if-changed=zvec.c");
        cc::Build::new()
            .file("zvec.c")
            .include(format!("{root}/zvec-upstream/src/include"))
            .compile("ams_zvec");
        println!("cargo:rustc-link-search=native={root}/zbuild/lib");
        println!("cargo:rustc-link-lib=dylib=zvec_c_api");
        println!("cargo:rustc-cfg=native_zvec");
    }
}
