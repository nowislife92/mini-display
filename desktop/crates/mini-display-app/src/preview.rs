//! Wake the existing single writer immediately. Never queue a preview for
//! replay on reconnect or wait for the 500 ms account scheduler.
use serde::{Deserialize, Serialize};
use std::time::{SystemTime, UNIX_EPOCH};
use std::{
    io,
    os::unix::{
        fs::{FileTypeExt, PermissionsExt},
        net::UnixDatagram,
    },
    path::Path,
};

#[derive(Serialize, Deserialize, Debug)]
pub(crate) struct Request {
    pub pick: u8,
    pub volume: Option<u8>,
    at: u64,
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as u64
}

impl Request {
    pub fn age(&self) -> u64 {
        now().abs_diff(self.at)
    }
    fn valid(&self) -> bool {
        (1..=mini_display_core::config::SOUND_LAST).contains(&self.pick)
            && self.volume.is_none_or(|v| v <= 100 && v % 10 == 0)
            && self.age() < 3000
    }
    /// `pick` is the number this board plays for [`Self::pick`].
    pub fn frame(&self, allowed: bool, pick: u8) -> Vec<u8> {
        let mut md = serde_json::json!({"preview": if allowed {pick} else {0}});
        if let Some(volume) = self.volume {
            md["vol"] = volume.into();
        }
        serde_json::json!({"md":md}).to_string().into_bytes()
    }
}

/// Send a short-lived sound request from a window or the command line.
pub fn play(dir: &Path, pick: u8, volume: Option<u8>) -> io::Result<()> {
    let req = Request { pick, volume, at: now() };
    if !req.valid() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let socket = UnixDatagram::unbound()?;
    socket.set_nonblocking(true)?;
    socket.send_to(&serde_json::to_vec(&req)?, dir.join("preview.sock"))?;
    Ok(())
}

pub(crate) fn listen(dir: &Path) -> io::Result<tokio::net::UnixDatagram> {
    let path = dir.join("preview.sock");
    if path.symlink_metadata().is_ok_and(|m| m.file_type().is_socket()) {
        std::fs::remove_file(&path)?;
    }
    let socket = tokio::net::UnixDatagram::bind(&path)?;
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))?;
    Ok(socket)
}

pub(crate) async fn receive(socket: &Option<tokio::net::UnixDatagram>) -> Request {
    let Some(socket) = socket else { return std::future::pending().await };
    let mut buf = [0; 128];
    loop {
        let Ok(n) = socket.recv(&mut buf).await else { return std::future::pending().await };
        if let Ok(req) = serde_json::from_slice::<Request>(&buf[..n]) {
            if req.valid() {
                return req;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn preview_wakes_without_a_tick_and_carries_its_gain() {
        let dir = std::env::temp_dir().join(format!("preview-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let listener = Some(listen(&dir).unwrap());
        assert!(play(&dir, 1, Some(33)).is_err());
        assert!(play(&dir, 10, None).is_err());
        let stale = Request { pick: 1, volume: None, at: now() - 4000 };
        assert!(!stale.valid());
        for vol in [Some(0), Some(30), Some(60), Some(100), None] {
            play(&dir, 3, vol).unwrap();
            let req = tokio::time::timeout(std::time::Duration::from_millis(300), receive(&listener)).await.unwrap();
            let frame = |allow| serde_json::from_slice::<serde_json::Value>(&req.frame(allow, req.pick)).unwrap();
            assert_eq!(frame(true)["md"]["preview"], 3);
            assert_eq!(frame(false)["md"]["preview"], 0);
            assert_eq!(frame(true)["md"].get("vol").and_then(|v| v.as_u64()), vol.map(u64::from));
            println!("preview socket to receiver: {} ms", req.age());
        }
        std::fs::remove_file(dir.join("preview.sock")).unwrap();
        std::fs::remove_dir(dir).unwrap();
    }
}
