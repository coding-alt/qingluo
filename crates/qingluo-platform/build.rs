fn main() {
    #[cfg(target_os = "macos")]
    {
        println!("cargo:rerun-if-changed=src/native/permissions_macos.m");
        cc::Build::new()
            .file("src/native/permissions_macos.m")
            .flag("-fobjc-arc")
            .flag("-fmodules")
            .compile("qingluo_permissions_macos");
        println!("cargo:rustc-link-lib=framework=AVFoundation");
        println!("cargo:rustc-link-lib=framework=Foundation");
    }
}
