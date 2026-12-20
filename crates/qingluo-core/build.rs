use std::path::PathBuf;
use std::process::Command;

fn fnv1a(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

fn main() {
    println!("cargo:rerun-if-changed=src/voice/apple_speech.m");
    println!("cargo:rerun-if-changed=src/voice/macos_audio.m");
    #[cfg(target_os = "macos")]
    {
        cc::Build::new()
            .file("src/voice/apple_speech.m")
            .file("src/voice/macos_audio.m")
            .flag("-fobjc-arc")
            .flag("-fmodules")
            .flag("-Wno-deprecated-declarations")
            .flag("-Wno-unused-parameter")
            .compile("qingluo_apple_speech");
        println!("cargo:rustc-link-lib=framework=Speech");
        println!("cargo:rustc-link-lib=framework=AVFoundation");
        println!("cargo:rustc-link-lib=framework=Foundation");

        // Build the stable keychain helper and embed it into the binary. It is
        // installed outside the .app bundle at runtime, so its code identity
        // stays the same across app rebuilds (no repeated keychain prompts).
        let manifest_dir = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
        let src = manifest_dir.join("src/keychain_helper.c");
        println!("cargo:rerun-if-changed=src/keychain_helper.c");
        let src_bytes = std::fs::read(&src).expect("read keychain_helper.c");
        let version = format!("{:016x}", fnv1a(&src_bytes));
        let out_dir = PathBuf::from(std::env::var("OUT_DIR").unwrap());
        let helper = out_dir.join("qingluo-keychain-helper");
        let arch = match std::env::var("CARGO_CFG_TARGET_ARCH").as_deref() {
            Ok("aarch64") => Some("arm64"),
            Ok("x86_64") => Some("x86_64"),
            _ => None,
        };
        let mut build = Command::new("cc");
        build.arg("-O2").arg("-Wno-deprecated-declarations");
        if let Some(arch) = arch {
            build.arg("-arch").arg(arch);
        }
        build
            .arg(format!("-DHELPER_VERSION=\"{version}\""))
            .args(["-framework", "Security", "-framework", "CoreFoundation", "-o"])
            .arg(&helper)
            .arg(&src);
        let status = build.status().expect("compile keychain helper");
        assert!(status.success(), "编译钥匙串助手失败");

        let sign_id = std::env::var("QINGLUO_SIGN_ID")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "Qingluo Local Signing".to_string());
        let signed = Command::new("codesign")
            .args(["--force", "--sign", &sign_id, "--identifier", "com.qingluo.keychain-helper", "--timestamp=none"])
            .arg(&helper)
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        if !signed {
            // Fresh checkout without the local certificate yet: ad-hoc signing
            // still gives the helper a stable identity for identical bytes.
            let st = Command::new("codesign")
                .args(["--force", "--sign", "-", "--identifier", "com.qingluo.keychain-helper", "--timestamp=none"])
                .arg(&helper)
                .status()
                .expect("ad-hoc sign keychain helper");
            assert!(st.success(), "签名钥匙串助手失败");
        }
        println!("cargo:rustc-env=QINGLUO_KEYCHAIN_HELPER_VERSION={version}");
    }
}
