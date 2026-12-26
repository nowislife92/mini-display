//! Mini Display USB communication and installation.
#![warn(missing_docs)]
pub mod device;
pub mod manifest;
pub use device::FirmwareInfo;
/// Lowercase SHA-256 for verifying the embedded factory image.
pub fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}
