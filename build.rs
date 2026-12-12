fn main() {
    for file in [
        "AudioDevices.swift",
        "Mixer.swift",
        "MixerRender.swift",
        "Mixer.plist",
        "AudioCapture.swift",
    ] {
        println!("cargo:rerun-if-changed=native/{file}");
    }
    println!("cargo:rerun-if-changed=native/AudioCapture.plist");
    println!("cargo:rerun-if-changed=native/SystemStats.swift");
    println!("cargo:rerun-if-changed=native/ControlCenter.swift");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("macos") {
        return;
    }
    let control =
        std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap()).join("overseer-control");
    assert!(
        std::process::Command::new("xcrun")
            .args([
                "swiftc",
                "-O",
                "native/ControlCenter.swift",
                "native/AudioDevices.swift",
                "-o"
            ])
            .arg(control)
            .status()
            .expect("Swift compiler required")
            .success(),
        "Control Center helper compilation failed"
    );
    let stats =
        std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap()).join("overseer-stats");
    assert!(
        std::process::Command::new("xcrun")
            .args(["swiftc", "-O", "native/SystemStats.swift", "-o"])
            .arg(stats)
            .status()
            .expect("Swift compiler required for macOS telemetry")
            .success(),
        "System stats helper compilation failed"
    );
    build_audio_helper(
        "audio",
        "AudioCapture.plist",
        &["native/AudioCapture.swift"],
    );
    build_audio_helper(
        "mixer",
        "Mixer.plist",
        &[
            "native/Mixer.swift",
            "native/MixerRender.swift",
            "native/AudioDevices.swift",
        ],
    );
}

fn build_audio_helper(name: &str, plist: &str, sources: &[&str]) {
    let out = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap())
        .join(format!("overseer-{name}"));
    let plist = std::env::current_dir().unwrap().join("native").join(plist);
    let status = std::process::Command::new("xcrun")
        .args(["swiftc", "-O"])
        .args(sources)
        .arg("-o")
        .arg(&out)
        .args([
            "-Xlinker",
            "-sectcreate",
            "-Xlinker",
            "__TEXT",
            "-Xlinker",
            "__info_plist",
            "-Xlinker",
        ])
        .arg(plist)
        .status()
        .expect("Swift compiler required for macOS audio capture");
    assert!(status.success(), "Audio helper compilation failed");
    assert!(
        std::process::Command::new("codesign")
            .args([
                "--force",
                "--sign",
                "-",
                "--identifier",
                &format!("local.overseer.{name}")
            ])
            .arg(&out)
            .status()
            .unwrap()
            .success()
    );
}
