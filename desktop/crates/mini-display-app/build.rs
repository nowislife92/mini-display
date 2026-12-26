//! Embed and verify this checkout’s factory image for the supported board.
use std::{
    env, fs,
    path::{Path, PathBuf},
};
fn board_software(manifest: &Path) {
    for name in ["CLAWDMETER_VERSION", "MINI_DISPLAY_NO_FIRMWARE", "PLATFORMIO"] {
        println!("cargo:rerun-if-env-changed={name}");
    }
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let file = out.join("board-software.bin");
    let root = manifest.ancestors().nth(3).unwrap().join("firmware");
    for part in ["src", "platformio.ini", "boards", "partitions", "scripts", "lib"] {
        let path = root.join(part);
        if path.exists() {
            println!("cargo:rerun-if-changed={}", path.display());
        }
    }
    let version = env::var("CLAWDMETER_VERSION").unwrap_or_default();
    if env::var("PROFILE").as_deref() != Ok("release")
        || env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("macos")
        || version.is_empty()
        || env::var("MINI_DISPLAY_NO_FIRMWARE").as_deref() == Ok("1")
    {
        fs::write(&file, []).unwrap();
        println!("cargo:rustc-env=MINI_BOARD_VERSION=");
        println!("cargo:rustc-env=MINI_BOARD_SHA256=");
        return;
    }
    let version = version.strip_prefix('v').unwrap_or(&version);
    assert!(
        version.split('.').count() == 3
            && version.split('.').all(|s| s.parse::<u32>().is_ok() && s.bytes().all(|c| c.is_ascii_digit())),
        "expected major.minor.patch for the bundled Mini Display firmware"
    );
    let tag = format!("mini-{version}");
    let board = "waveshare_amoled_216";
    // esptool splits absolute output paths containing spaces. Keep SCons
    // output relative to the firmware project, isolated from manual builds
    // and any other Cargo target directories building this checkout.
    let sha256 = |bytes: &[u8]| -> String {
        use sha2::Digest as _;
        sha2::Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
    };
    let target = sha256(out.as_os_str().as_encoded_bytes());
    let build = PathBuf::from(format!(".pio/mini-app-{}", &target[..16]));
    let pio = env::var_os("PLATFORMIO")
        .map(PathBuf::from)
        .or_else(|| {
            env::var_os("HOME").map(|home| PathBuf::from(home).join(".platformio/penv/bin/pio")).filter(|p| p.is_file())
        })
        .unwrap_or_else(|| PathBuf::from("pio"));
    let artifacts = root.join(&build).join(board);
    let image = artifacts.join("firmware.factory.bin");
    // PlatformIO merges in a post-action on firmware.bin. Force that
    // action to run even on a warm build without touching the USB port.
    for artifact in [&image, &artifacts.join("firmware.bin")] {
        if artifact.exists() {
            fs::remove_file(artifact).unwrap();
        }
    }
    let status = std::process::Command::new(pio)
        .current_dir(&root)
        .env("PLATFORMIO_BUILD_DIR", &build)
        .env("PLATFORMIO_BUILD_FLAGS", format!(r#"-DCLAWD_VERSION=\"{tag}\""#))
        .args(["run", "-e", board])
        .status()
        .expect("PlatformIO is required to build Mini Display board software");
    assert!(status.success(), "failed to build bundled board software");
    let data = fs::read(&image).expect("PlatformIO must produce a merged factory image");
    let app = data.get(0x10000..).expect("truncated factory image");
    for marker in [&tag[..], board] {
        let needle = format!("{marker}\0");
        assert!(
            app.windows(needle.len()).any(|w| w == needle.as_bytes()),
            "firmware identity mismatch: missing {marker}"
        );
    }
    assert!(
        data[0] == 0xe9 && app[0] == 0xe9 && data[0x8000..0x8002] == [0xaa, 0x50],
        "expected a merged ESP32-S3 image"
    );
    println!("cargo:rustc-env=MINI_BOARD_SHA256={}", sha256(&data));
    println!("cargo:rustc-env=MINI_BOARD_VERSION={tag}");
    fs::write(file, &data).unwrap();
}

fn main() {
    println!("cargo:rerun-if-changed=src/notification_center.m");
    cc::Build::new()
        .file("src/notification_center.m")
        .flag("-fobjc-arc")
        .flag("-fblocks")
        .compile("mini_notifications");
    println!("cargo:rustc-link-lib=framework=UserNotifications");
    println!("cargo:rerun-if-changed=src/tray/panel.m");
    cc::Build::new().file("src/tray/panel.m").flag("-fobjc-arc").flag("-fblocks").compile("mini_panel");
    println!("cargo:rustc-link-lib=framework=QuartzCore");
    println!("cargo:rerun-if-changed=src/location.m");
    cc::Build::new().file("src/location.m").flag("-fobjc-arc").compile("mini_location");
    println!("cargo:rustc-link-lib=framework=CoreLocation");
    let manifest = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    board_software(&manifest);
}
