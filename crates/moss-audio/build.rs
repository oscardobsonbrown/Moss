use std::env;
use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=swift/MossAudioHelper.swift");

    #[cfg(target_os = "macos")]
    {
        let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR"));
        let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("MANIFEST_DIR"));
        let swift_src = manifest_dir.join("swift/MossAudioHelper.swift");
        let helper_out = out_dir.join("moss-audio-helper");

        let arch = env::var("CARGO_CFG_TARGET_ARCH").unwrap_or_else(|_| "arm64".into());
        let swift_arch = if arch == "aarch64" { "arm64" } else { &arch };
        let swift_target = format!("{swift_arch}-apple-macosx14.0");

        let status = Command::new("swiftc")
            .arg("-O")
            .arg("-parse-as-library")
            .arg("-target")
            .arg(&swift_target)
            .arg(&swift_src)
            .arg("-o")
            .arg(&helper_out)
            .arg("-framework")
            .arg("AVFoundation")
            .arg("-framework")
            .arg("CoreAudio")
            .arg("-framework")
            .arg("CoreMedia")
            .arg("-framework")
            .arg("Speech")
            .arg("-framework")
            .arg("Foundation")
            .status()
            .expect("failed to invoke swiftc for moss-audio-helper");

        if !status.success() {
            panic!("swiftc failed compiling MossAudioHelper.swift (status: {status})");
        }

        // Copy helper beside Cargo target profile output for local dev runs.
        if let Some(target_profile_dir) = out_dir.ancestors().nth(3) {
            let dest = target_profile_dir.join("moss-audio-helper");
            if let Err(err) = std::fs::copy(&helper_out, &dest) {
                println!(
                    "cargo:warning=could not copy moss-audio-helper to {}: {err}",
                    dest.display()
                );
            }
        }
        println!(
            "cargo:rustc-env=MOSS_AUDIO_HELPER_PATH={}",
            helper_out.display()
        );
    }
}
