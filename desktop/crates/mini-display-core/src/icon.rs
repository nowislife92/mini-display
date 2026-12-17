//! Project icons for the board's chat cards (board v2): fetched from Orca's
//! `repoIcon` (a favicon URL or a `data:` image), shrunk to 36×36 by the app
//! (`mini-display-app`'s `board_icon`, which has the image decoders), packed
//! here as LVGL's planar RGB565A8 and sent in `{"ic":…}` chunks.

use std::time::Duration;

use sha2::{Digest, Sha256};

/// The icon's side on the board.
pub const ICON_SIDE: usize = 36;
/// Its bytes: the RGB565 plane (little endian), then the alpha plane.
pub const ICON_BYTES: usize = ICON_SIDE * ICON_SIDE * 3;
/// Raw bytes per chunk: 270 → 360 base64 characters, well inside a 500-byte write.
pub const CHUNK_RAW: usize = 270;
/// The most an icon download may be.
pub const MAX_DOWNLOAD: u64 = 512 * 1024;

/// The image bytes behind `src`: an http(s) URL (blocking, `timeout`) or a
/// `data:<type>;base64,<data>` URI.
pub fn fetch(src: &str, timeout: Duration) -> Result<Vec<u8>, String> {
    if let Some(rest) = src.strip_prefix("data:") {
        let (meta, data) = rest.split_once(',').ok_or("data URI without a comma")?;
        if !meta.ends_with(";base64") {
            return Err("data URI isn't base64".into());
        }
        return b64_decode(data).ok_or_else(|| "data URI: bad base64".into());
    }
    if !(src.starts_with("http://") || src.starts_with("https://")) {
        return Err("not an http(s) or data URL".into());
    }
    let agent: ureq::Agent =
        ureq::Agent::config_builder().http_status_as_error(false).timeout_global(Some(timeout)).build().into();
    let mut resp = agent.get(src).header("User-Agent", "clawdmeter").call().map_err(|e| e.to_string())?;
    if !resp.status().is_success() {
        return Err(format!("HTTP {}", resp.status().as_u16()));
    }
    resp.body_mut().with_config().limit(MAX_DOWNLOAD).read_to_vec().map_err(|e| e.to_string())
}

/// Pack 36×36 RGBA8 pixels (row-major) as RGB565A8.
pub fn pack_rgb565a8(rgba: &[u8]) -> Result<Vec<u8>, String> {
    let n = ICON_SIDE * ICON_SIDE;
    if rgba.len() != n * 4 {
        return Err(format!("expected {} RGBA bytes, got {}", n * 4, rgba.len()));
    }
    let mut out = vec![0u8; ICON_BYTES];
    for (i, px) in rgba.as_chunks::<4>().0.iter().enumerate() {
        let (r, g, b, a) = (u16::from(px[0]), u16::from(px[1]), u16::from(px[2]), px[3]);
        let v = (r >> 3) << 11 | (g >> 2) << 5 | (b >> 3);
        out[i * 2] = (v & 0xFF) as u8;
        out[i * 2 + 1] = (v >> 8) as u8;
        out[n * 2 + i] = a;
    }
    Ok(out)
}

/// The icon's key: 6 hex digits of its packed bytes' SHA-256, so the same
/// picture is the same key on every computer and across restarts.
pub fn key(icon: &[u8]) -> String {
    Sha256::digest(icon).iter().take(3).map(|b| format!("{b:02x}")).collect()
}

/// The `{"ic":key,"n":i,"of":N,"d":base64}` writes for one icon, in order.
pub fn chunks(key: &str, icon: &[u8]) -> Vec<String> {
    let of = icon.len().div_ceil(CHUNK_RAW);
    icon.chunks(CHUNK_RAW)
        .enumerate()
        .map(|(n, part)| format!(r#"{{"ic":"{key}","n":{n},"of":{of},"d":"{}"}}"#, b64_encode(part)))
        .collect()
}

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Standard base64 with padding.
pub fn b64_encode(data: &[u8]) -> String {
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for c in data.chunks(3) {
        let v = u32::from(c[0]) << 16 | u32::from(*c.get(1).unwrap_or(&0)) << 8 | u32::from(*c.get(2).unwrap_or(&0));
        out.push(B64[(v >> 18) as usize & 63] as char);
        out.push(B64[(v >> 12) as usize & 63] as char);
        out.push(if c.len() > 1 { B64[(v >> 6) as usize & 63] as char } else { '=' });
        out.push(if c.len() > 2 { B64[v as usize & 63] as char } else { '=' });
    }
    out
}

/// Standard base64 (padding optional; whitespace ignored). `None` on a bad character.
pub fn b64_decode(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len() * 3 / 4);
    let (mut acc, mut bits) = (0u32, 0u32);
    for c in text.bytes().filter(|c| !c.is_ascii_whitespace()) {
        if c == b'=' {
            break;
        }
        let v = B64.iter().position(|&x| x == c)? as u32;
        acc = acc << 6 | v;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn planar_layout_and_size() {
        let mut rgba = vec![0u8; ICON_SIDE * ICON_SIDE * 4];
        rgba[..4].copy_from_slice(&[0xFF, 0x00, 0x00, 0x80]); // first pixel: red, half alpha
        let icon = pack_rgb565a8(&rgba).unwrap();
        assert_eq!(icon.len(), 3888);
        assert_eq!(&icon[..2], &[0x00, 0xF8], "RGB565 little endian");
        assert_eq!(icon[ICON_SIDE * ICON_SIDE * 2], 0x80, "alpha plane after the colour plane");
        assert!(pack_rgb565a8(&[0; 10]).is_err());
    }

    #[test]
    fn chunks_under_500_and_reassemble() {
        let icon: Vec<u8> = (0..ICON_BYTES).map(|i| (i * 7 % 251) as u8).collect();
        let writes = chunks("3f9a1c", &icon);
        assert_eq!(writes.len(), 15);
        let mut back = Vec::new();
        for (n, w) in writes.iter().enumerate() {
            assert!(w.len() <= 500, "chunk {n} is {} bytes", w.len());
            let v: serde_json::Value = serde_json::from_str(w).unwrap();
            assert_eq!(v["ic"], "3f9a1c");
            assert_eq!(v["n"], n);
            assert_eq!(v["of"], 15);
            back.extend(b64_decode(v["d"].as_str().unwrap()).unwrap());
        }
        assert_eq!(back, icon);
    }

    #[test]
    fn data_uri() {
        assert_eq!(fetch("data:image/png;base64,aGVsbG8=", Duration::from_secs(1)).unwrap(), b"hello");
        assert!(fetch("data:image/svg+xml,<svg/>", Duration::from_secs(1)).is_err());
        assert!(fetch("file:///etc/passwd", Duration::from_secs(1)).is_err());
    }

    #[test]
    fn key_stable() {
        let icon = vec![1u8; ICON_BYTES];
        assert_eq!(key(&icon), key(&icon.clone()));
        assert_eq!(key(&icon).len(), 6);
        assert_ne!(key(&icon), key(&[2u8; ICON_BYTES]));
    }

    #[test]
    fn base64_round_trip() {
        for n in 0..10 {
            let data: Vec<u8> = (0..n).map(|i| (i * 37) as u8).collect();
            assert_eq!(b64_decode(&b64_encode(&data)).unwrap(), data);
        }
        assert_eq!(b64_encode(b"hello"), "aGVsbG8=");
        assert_eq!(b64_decode("aGVs$"), None);
    }
}
