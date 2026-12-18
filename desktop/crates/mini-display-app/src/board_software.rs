//! All UI installs resolve the firmware embedded in the signed executable.
//! The explicit wifi-update developer command validates local images separately.
use mini_display_flash::{device, sha256_hex};
use std::sync::OnceLock;

/// Message used for an unbundled build or failed integrity check.
pub const MISSING: &str = "No board software in this build";
const BOARD: &str = "waveshare_amoled_216";
const MERGED: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/board-software.bin"));

/// A checked merged image and its exact application partition payload.
#[derive(Debug)]
pub struct Software {
    version: &'static str,
    digest: &'static str,
    merged: &'static [u8],
    app: &'static [u8],
}
impl Software {
    fn verify(version: &'static str, digest: &'static str, data: &'static [u8]) -> Option<Self> {
        if !valid_version(version) || sha256_hex(data) != digest || data.first() != Some(&0xe9) {
            return None;
        }
        let app = device::app_image(data)?;
        for marker in [version, BOARD] {
            let needle = format!("{marker}\0");
            if !app.windows(needle.len()).any(|w| w == needle.as_bytes()) {
                return None;
            }
        }
        Some(Self { version, digest, merged: data, app })
    }
    /// The target PlatformIO environment.
    pub fn env(&self) -> &'static str {
        BOARD
    }
    /// Board version, including its Mini Display prefix.
    pub fn version(&self) -> &'static str {
        self.version
    }
    /// Expected digest of the complete USB image.
    pub fn sha256(&self) -> &'static str {
        self.digest
    }
    /// USB always uses the merged image.
    pub fn merged(&self) -> &'static [u8] {
        self.merged
    }
    pub(crate) fn application(&self) -> &[u8] {
        self.app
    }
    pub(crate) fn for_request(&self, env: &str, version: &str, sha256: &str) -> Option<&'static [u8]> {
        (env == BOARD && version == self.version && sha256_hex(self.app) == sha256).then_some(self.app)
    }
}
/// Resolve once, fail closed on an absent image, wrong target or corrupt bytes.
pub fn bundled() -> Option<&'static Software> {
    static VERIFIED: OnceLock<Option<Software>> = OnceLock::new();
    VERIFIED.get_or_init(|| Software::verify(env!("MINI_BOARD_VERSION"), env!("MINI_BOARD_SHA256"), MERGED)).as_ref()
}
pub(crate) fn valid_version(v: &str) -> bool {
    v.strip_prefix("mini-").is_some_and(|s| {
        s.split('.').count() == 3
            && s.split('.').all(|n| n.parse::<u32>().is_ok() && n.bytes().all(|b| b.is_ascii_digit()))
    })
}
pub(crate) fn supports(env: Option<&str>) -> bool {
    bundled().is_some_and(|image| env.is_none_or(|e| e == image.env()))
}
pub(crate) fn available_version(env: Option<&str>) -> Option<&'static str> {
    let image = bundled()?;
    (env? == image.env()).then_some(image.version())
}
#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> (&'static [u8], &'static str) {
        let mut bytes = vec![0u8; 0x10000];
        bytes[0] = 0xe9;
        bytes[0x8000..0x8008].copy_from_slice(&[0xaa, 0x50, 0, 0, 0, 0, 1, 0]);
        bytes.extend_from_slice(b"\xe9waveshare_amoled_216\0mini-2.9.0\0");
        let hash = sha256_hex(&bytes);
        (bytes.leak(), hash.leak())
    }
    #[test]
    fn unbundled_build_has_neither_source_nor_offer() {
        assert!(Software::verify("", "", &[]).is_none());
        if MERGED.is_empty() {
            assert!(bundled().is_none());
            assert!(!supports(None));
            assert_eq!(available_version(Some(BOARD)), None);
        }
    }
    #[test]
    fn usb_accepts_only_verified_mini_factory_image() {
        let (bytes, sha) = fixture();
        for version in ["v2.8.0", "2.8.0", "mini-", "mini-2.9.1", "mini-2.9.0/../x"] {
            assert!(Software::verify(version, sha, bytes).is_none());
        }
        assert!(Software::verify("mini-2.9.0", "bogus", bytes).is_none());
        let fw = Software::verify("mini-2.9.0", sha, bytes).unwrap();
        assert_eq!(fw.merged(), bytes);
        assert_eq!(fw.env(), BOARD);
    }
    #[test]
    fn bluetooth_only_takes_the_matching_embedded_partition() {
        let (bytes, sha) = fixture();
        let fw = Software::verify("mini-2.9.0", sha, bytes).unwrap();
        let hash = sha256_hex(&bytes[0x10000..]);
        assert_eq!(fw.for_request(BOARD, "mini-2.9.0", &hash), Some(&bytes[0x10000..]));
        assert!(fw.for_request(BOARD, "v2.8.0", &hash).is_none());
        assert!(fw.for_request("other", "mini-2.9.0", &hash).is_none());
        assert!(fw.for_request(BOARD, "mini-2.9.0", &sha256_hex(b"cached official image")).is_none());
    }
}
