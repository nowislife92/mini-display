//! Talking to a board over USB: find ports, ask running firmware `info`,
//! probe the chip in ROM download mode, and write a merged image at 0x0.
//!
//! Every supported board enumerates as Espressif's native USB-Serial-JTAG
//! (`303A:1001`), which tells us only "an ESP32 is here". Detection is three
//! probes, cheapest first: the firmware's `info` serial command, then chip +
//! flash size from the ROM, then the user picks among what's left.

use std::io::{Read, Write};
use std::ops::Range;
use std::time::{Duration, Instant};

use espflash::connection::{Connection, ResetAfterOperation, ResetBeforeOperation};
use espflash::flasher::Flasher;
use espflash::image_format::Segment;
use espflash::target::{Chip, ProgressCallbacks};
use serde::Deserialize;
use serialport::{SerialPortType, UsbPortInfo};

/// Espressif USB vendor id.
pub const ESPRESSIF_VID: u16 = 0x303A;
/// Native USB-Serial-JTAG product id.
pub const USB_JTAG_PID: u16 = 0x1001;
/// Device-side errors. `Display` is written for people: what happened and
/// what to do about it.
#[derive(Debug)]
pub enum DeviceError {
    /// The OS refused access to the port.
    PermissionDenied {
        /// The port.
        port: String,
    },
    /// Another program has the port open.
    Busy {
        /// The port.
        port: String,
    },
    /// The board went away (unplugged, or reset onto another port).
    Disconnected,
    /// The board didn't answer the ROM bootloader handshake.
    NoBootloader(String),
    /// The board's chip doesn't match the image.
    WrongChip {
        /// What the board has, e.g. `esp32c6`.
        found: String,
        /// What the image is built for.
        expected: String,
    },
    /// Some other serial failure.
    Serial(String),
    /// espflash failed while writing.
    Flash(String),
    /// The port isn't a USB port we can describe to espflash.
    NotUsb(String),
    /// The image was written, but after the restart the board didn't come
    /// back answering `info` as the expected firmware.
    NotConfirmed {
        /// The env that was flashed.
        expected: String,
        /// What answered instead (`None`: nothing did).
        found: Option<FirmwareInfo>,
    },
}

impl std::fmt::Display for DeviceError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DeviceError::PermissionDenied { port } => write!(f, "Permission denied for {port}."),
            DeviceError::Busy { .. } => write!(f, "Another app is using the board's USB port. Close it and try again."),
            DeviceError::Disconnected => write!(f, "The board disconnected. Reconnect USB and retry."),
            DeviceError::NoBootloader(_) => {
                write!(f, "The board didn't respond. Unplug it, hold BOOT while you plug it back in, then try again.")
            }
            DeviceError::WrongChip { found, expected } => write!(
                f,
                "This board has an {}, but that firmware is for an {}. Connect the AMOLED 2.16.",
                pretty_chip(found),
                pretty_chip(expected)
            ),
            DeviceError::Serial(e) => write!(f, "Couldn't talk to the board ({e})."),
            DeviceError::Flash(e) => write!(f, "Flashing stopped ({e}). Unplug the board, plug it back in and retry."),
            DeviceError::NotUsb(p) => write!(f, "{p} isn't a USB serial port."),
            DeviceError::NotConfirmed { found: None, .. } => write!(
                f,
                "The firmware was written, but the board didn't answer after restarting. Unplug it and plug it \
                 back in; if it still doesn't come up, flash it again."
            ),
            DeviceError::NotConfirmed { expected, found: Some(info) } => write!(
                f,
                "The board restarted, but it reports {} firmware instead of {expected}. Flash it again.",
                info.env
            ),
        }
    }
}

/// `esp32s3` → `ESP32-S3`.
pub fn pretty_chip(id: &str) -> String {
    let up = id.to_ascii_uppercase();
    match up.strip_prefix("ESP32") {
        Some(rest) if !rest.is_empty() && !rest.starts_with('-') => format!("ESP32-{rest}"),
        _ => up,
    }
}

impl DeviceError {
    /// Classify a failure to open `port`.
    pub fn from_open(port: &str, e: serialport::Error) -> Self {
        use serialport::ErrorKind as K;
        match e.kind() {
            K::Io(std::io::ErrorKind::PermissionDenied) => DeviceError::PermissionDenied { port: port.to_owned() },
            K::Io(std::io::ErrorKind::NotFound) => DeviceError::Disconnected,
            // EBUSY / TIOCEXCL on POSIX, ACCESS_DENIED on Windows (another
            // handle holds it), or a vanished device.
            K::NoDevice if list_ports().iter().any(|p| p.path == port) => DeviceError::Busy { port: port.to_owned() },
            K::NoDevice => DeviceError::Disconnected,
            _ => DeviceError::Serial(e.to_string()),
        }
    }

    fn from_io(e: std::io::Error) -> Self {
        match e.kind() {
            std::io::ErrorKind::BrokenPipe | std::io::ErrorKind::NotFound | std::io::ErrorKind::NotConnected => {
                DeviceError::Disconnected
            }
            _ => DeviceError::Serial(e.to_string()),
        }
    }
}

impl std::error::Error for DeviceError {}

/// An ESP32 USB port.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EspPort {
    /// OS path (`/dev/ttyACM0`, `COM5`, `/dev/cu.usbmodem101`).
    pub path: String,
    /// USB details.
    pub vid: u16,
    /// Product id.
    pub pid: u16,
    /// USB serial number (the chip MAC on USB-Serial-JTAG).
    pub serial_number: Option<String>,
}

/// Espressif USB ports currently attached.
pub fn list_ports() -> Vec<EspPort> {
    let ports = serialport::available_ports().unwrap_or_default();
    let mut out: Vec<EspPort> = ports
        .into_iter()
        .filter_map(|p| match p.port_type {
            SerialPortType::UsbPort(u) if u.vid == ESPRESSIF_VID => {
                Some(EspPort { path: p.port_name, vid: u.vid, pid: u.pid, serial_number: u.serial_number })
            }
            _ => None,
        })
        // macOS lists each device as /dev/tty.* and /dev/cu.*; use cu.
        .filter(|p| !p.path.starts_with("/dev/tty.usb"))
        .collect();
    out.sort_by(|a, b| a.path.cmp(&b.path));
    out
}

/// What running Clawdmeter firmware says about itself (`info` command).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct FirmwareInfo {
    /// PlatformIO env.
    pub env: String,
    /// Firmware version.
    pub ver: String,
    /// Panel / board revision (may be empty).
    #[serde(default, deserialize_with = "string_or_number")]
    pub rev: String,
    /// Link mode, e.g. `ble`.
    #[serde(default)]
    pub link: String,
}

fn string_or_number<'de, D: serde::Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    let v = serde_json::Value::deserialize(d)?;
    Ok(match v {
        serde_json::Value::String(s) => s,
        serde_json::Value::Null => String::new(),
        other => other.to_string(),
    })
}

/// Find the `info` reply among serial output lines (boot logs, `{"ready":true}`
/// and other chatter are skipped).
pub fn parse_info_output(text: &str) -> Option<FirmwareInfo> {
    text.lines()
        .filter_map(|l| {
            let l = l.trim();
            let start = l.find('{')?;
            serde_json::from_str::<FirmwareInfo>(&l[start..]).ok()
        })
        .find(|i| !i.env.is_empty())
}

/// Probe 1: send `info\n` to running firmware and wait for the JSON reply.
/// Opening the port doesn't reset the S3/C6 USB-Serial-JTAG (DTR/RTS are
/// left as the OS sets them, like the serial scripts in the
/// `flashing-and-probing-boards` skill).
pub fn probe_info(port: &str, timeout: Duration) -> Result<Option<FirmwareInfo>, DeviceError> {
    let mut sp = serialport::new(port, 115_200)
        .timeout(Duration::from_millis(100))
        .open()
        .map_err(|e| DeviceError::from_open(port, e))?;
    let _ = sp.clear(serialport::ClearBuffer::Input);
    sp.write_all(b"\ninfo\n").map_err(DeviceError::from_io)?;
    let start = Instant::now();
    let mut acc = String::new();
    let mut buf = [0u8; 512];
    while start.elapsed() < timeout {
        match sp.read(&mut buf) {
            Ok(n) if n > 0 => {
                acc.push_str(&String::from_utf8_lossy(&buf[..n]));
                if let Some(info) = parse_info_output(&acc) {
                    return Ok(Some(info));
                }
            }
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::TimedOut => {}
            Err(e) => return Err(DeviceError::from_io(e)),
        }
    }
    abandon_output(&*sp);
    Ok(None)
}

/// Send one firmware serial command (`unpair`, …) and return
/// the first JSON reply line that has `key`. Like [`probe_info`], opening the
/// port doesn't reset the board.
pub fn query_json(
    port: &str,
    command: &str,
    key: &str,
    timeout: Duration,
) -> Result<Option<serde_json::Value>, DeviceError> {
    let mut sp = serialport::new(port, 115_200)
        .timeout(Duration::from_millis(100))
        .open()
        .map_err(|e| DeviceError::from_open(port, e))?;
    let _ = sp.clear(serialport::ClearBuffer::Input);
    let reply = serial_exchange(&mut sp, command, key, timeout);
    abandon_output(&*sp);
    reply
}

/// A port the board stopped reading keeps our bytes queued, and both a drain
/// and the close would then wait for them without a time limit.
fn abandon_output(sp: &dyn serialport::SerialPort) {
    let _ = sp.clear(serialport::ClearBuffer::Output);
}

/// False when an open port doesn't take the bytes: no answer, not an error.
fn send(sp: &mut impl Write, bytes: &[u8]) -> Result<bool, DeviceError> {
    match sp.write_all(bytes) {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::TimedOut => Ok(false),
        Err(e) => Err(DeviceError::from_io(e)),
    }
}

fn serial_exchange(
    sp: &mut (impl Read + Write),
    command: &str,
    key: &str,
    timeout: Duration,
) -> Result<Option<serde_json::Value>, DeviceError> {
    if !send(sp, format!("\n{command}\n").as_bytes())? {
        return Ok(None);
    }
    let start = Instant::now();
    let mut nudges = 0;
    let mut acc = Vec::new();
    let mut buf = [0u8; 512];
    while start.elapsed() < timeout {
        match sp.read(&mut buf) {
            Ok(n) if n > 0 => {
                // A USB packet can end in the middle of a network name.
                // Decode from the original bytes only after a line terminator.
                acc.extend_from_slice(&buf[..n]);
                if !buf[..n].contains(&b'\n') {
                    continue;
                }
                if let Some(v) = find_json_with(&String::from_utf8_lossy(&acc), key) {
                    return Ok(Some(v));
                }
            }
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::TimedOut => {
                // The S3 USB-Serial-JTAG driver can hold the last few bytes
                // until the next line of output. Wake it with a read-only
                // query. Never replay a payload or a destructive command.
                if nudges < 3 && (command == "info" || key == "ok") {
                    if !send(sp, b"\ninfo\n")? {
                        return Ok(None);
                    }
                    nudges += 1;
                }
            }
            Err(e) => return Err(DeviceError::from_io(e)),
        }
    }
    Ok(None)
}

/// The first complete line of `text` that parses as a JSON object with `key`.
pub fn find_json_with(text: &str, key: &str) -> Option<serde_json::Value> {
    text.split_inclusive('\n').filter(|l| l.ends_with('\n')).find_map(|l| {
        let l = l.trim();
        let v: serde_json::Value = serde_json::from_str(&l[l.find('{')?..]).ok()?;
        v.get(key).is_some().then_some(v)
    })
}

fn chip_id(c: Chip) -> String {
    c.to_string().chars().filter(char::is_ascii_alphanumeric).collect::<String>().to_ascii_lowercase()
}

fn usb_info(port: &str) -> Result<UsbPortInfo, DeviceError> {
    serialport::available_ports()
        .map_err(|e| DeviceError::Serial(e.to_string()))?
        .into_iter()
        .find(|p| p.port_name == port)
        .and_then(|p| match p.port_type {
            SerialPortType::UsbPort(u) => Some(u),
            _ => None,
        })
        .ok_or_else(|| DeviceError::NotUsb(port.to_owned()))
}

/// Refuse to interrupt another process, including a monitor using the tty alias.
pub fn check_free(port: &str) -> Result<(), DeviceError> {
    let mut paths = vec![port.to_string()];
    let alias = port.replacen("/dev/cu.", "/dev/tty.", 1);
    if alias != port && std::path::Path::new(&alias).exists() {
        paths.push(alias);
    }
    let output = std::process::Command::new("/usr/sbin/lsof")
        .args(["-n", "-t", "--"])
        .args(paths)
        .output()
        .map_err(DeviceError::from_io)?;
    if !output.stdout.is_empty() {
        return Err(DeviceError::Busy { port: port.into() });
    }
    if output.status.code() != Some(1) {
        return Err(DeviceError::Serial("Couldn’t check the USB port.".into()));
    }
    Ok(())
}

/// Pulse EN with the download strap deasserted. Only after our own installer
/// has closed (or was terminated); never pulse a port occupied by a monitor.
pub fn recover(port: &str) -> Result<(), DeviceError> {
    check_free(port)?;
    let mut sp = serialport::new(port, 115200).open().map_err(|e| DeviceError::from_open(port, e))?;
    let err = |e: serialport::Error| DeviceError::Serial(e.to_string());
    sp.write_data_terminal_ready(false).map_err(err)?;
    sp.write_request_to_send(true).map_err(err)?;
    std::thread::sleep(Duration::from_millis(200));
    sp.write_request_to_send(false).map_err(err)
}

fn connect(port: &str, after: ResetAfterOperation) -> Result<Flasher, DeviceError> {
    check_free(port)?;
    let info = usb_info(port)?;
    let serial = serialport::new(port, 115_200).open_native().map_err(|e| DeviceError::from_open(port, e))?;
    let conn = Connection::new(serial, info, after, ResetBeforeOperation::DefaultReset, 115_200);
    Flasher::connect(conn, true, true, false, None, None).map_err(|e| DeviceError::NoBootloader(e.to_string()))
}

/// Flash progress.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlashProgress {
    /// Started writing `total` bytes.
    Start {
        /// Bytes to write.
        total: usize,
    },
    /// `done` bytes written so far.
    Write {
        /// Bytes written.
        done: usize,
    },
    /// Checking the written data.
    Verify,
    /// Finished.
    Done,
}

/// Reports espflash's per-segment progress as bytes of the whole image, so a
/// write split around NVS still reads as a single 0..total run.
struct Progress<'a, F: FnMut(FlashProgress)> {
    report: &'a mut F,
    /// `(flash address, image bytes before it, length)` per segment.
    segments: Vec<(u32, usize, usize)>,
    /// The segment being written, as `(bytes before it, length)`.
    current: (usize, usize),
    /// espflash's unit count for the current segment, from `init`.
    units: usize,
}

impl<F: FnMut(FlashProgress)> ProgressCallbacks for Progress<'_, F> {
    fn init(&mut self, addr: u32, total: usize) {
        self.units = total.max(1);
        if let Some(&(_, base, len)) = self.segments.iter().find(|s| s.0 == addr) {
            self.current = (base, len);
        }
    }
    fn update(&mut self, current: usize) {
        let (base, len) = self.current;
        let done = base + current.min(self.units) * len / self.units;
        (self.report)(FlashProgress::Write { done });
    }
    fn verifying(&mut self) {
        (self.report)(FlashProgress::Verify);
    }
    fn finish(&mut self, _skipped: bool) {}
}

/// Partition table offset in every supported layout.
const PARTITION_TABLE: usize = 0x8000;

/// Ranges of a merged image that must not be written: NVS (`data/nvs`) and
/// NVS keys (`data/nvs_keys`). They hold the BLE bonds and the device's
/// settings; a merged image only covers them with 0xFF padding, and writing
/// that would unpair the board from every host.
pub fn preserved_ranges(image: &[u8]) -> Vec<Range<usize>> {
    let table = image.get(PARTITION_TABLE..PARTITION_TABLE + 0xC00).unwrap_or(&[]);
    let mut out = Vec::new();
    for e in table.as_chunks::<32>().0 {
        if e[..2] != [0xAA, 0x50] {
            break;
        }
        let (kind, subtype) = (e[2], e[3]);
        let off = u32::from_le_bytes([e[4], e[5], e[6], e[7]]) as usize;
        let size = u32::from_le_bytes([e[8], e[9], e[10], e[11]]) as usize;
        if kind == 0x01 && (subtype == 0x02 || subtype == 0x04) {
            out.push(off..off.saturating_add(size));
        }
    }
    out.sort_by_key(|r| r.start);
    out
}

/// First byte of an ESP application image (`esp_image_header_t.magic`).
const APP_IMAGE_MAGIC: u8 = 0xE9;

/// The application image inside a merged image: everything from the first
/// app partition in its partition table on, which is what an update over
/// Bluetooth writes into the board's spare app slot. `None` for an image
/// with no partition table, no app partition, or no app image there.
pub fn app_image(image: &[u8]) -> Option<&[u8]> {
    let table = image.get(PARTITION_TABLE..PARTITION_TABLE + 0xC00)?;
    let off = table
        .as_chunks::<32>()
        .0
        .iter()
        .take_while(|e| e[..2] == [0xAA, 0x50])
        .find_map(|e| (e[2] == 0x00).then(|| u32::from_le_bytes([e[4], e[5], e[6], e[7]]) as usize))?;
    let app = image.get(off..)?;
    (app.first() == Some(&APP_IMAGE_MAGIC)).then_some(app)
}

/// The parts of `0..len` outside `preserved` (sorted), as write segments.
pub fn write_segments(len: usize, preserved: &[Range<usize>]) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    let mut at = 0;
    for r in preserved {
        if r.start >= len {
            break;
        }
        if r.start > at {
            out.push(at..r.start);
        }
        at = at.max(r.end);
    }
    if at < len {
        out.push(at..len);
    }
    out
}

/// How long the new firmware gets to boot and answer `info` after the reset.
pub const BOOT_CONFIRM_TIMEOUT: Duration = Duration::from_secs(20);

/// Write a merged image from 0x0, restart into it, and wait for it to answer
/// `info` (see [`flash_and_confirm`]).
pub fn flash_and_confirm(
    port: &str,
    image: &[u8],
    mut progress: impl FnMut(FlashProgress),
) -> Result<FirmwareInfo, DeviceError> {
    let serial_number = usb_info(port)?.serial_number;
    // NoResetNoStub: espflash's own end-of-write reset is skipped, so the
    // chip is reset exactly once, by `restart_into_app`.
    let mut f = connect(port, ResetAfterOperation::NoResetNoStub)?;
    let got = chip_id(f.chip());
    if got != "esp32s3" {
        let _ = restart_into_app(&mut f);
        return Err(DeviceError::WrongChip { found: got, expected: "esp32s3".to_string() });
    }
    // One write session for every segment: the chip is reset when it ends,
    // so a second session would find no bootloader.
    let ranges = write_segments(image.len(), &preserved_ranges(image));
    let total = ranges.iter().map(|r| r.len()).sum();
    let mut base = 0;
    let mut table = Vec::new();
    let mut segments = Vec::new();
    for r in ranges {
        table.push((r.start as u32, base, r.len()));
        base += r.len();
        let mut data = image[r.clone()].to_vec();
        data.resize(data.len().next_multiple_of(4), 0xFF);
        segments.push(Segment { addr: r.start as u32, data: data.into() });
    }
    progress(FlashProgress::Start { total });
    let mut cb = Progress { report: &mut progress, segments: table, current: (0, 0), units: 1 };
    if let Err(e) = f.write_bins_to_flash(&segments, &mut cb) {
        let _ = restart_into_app(&mut f);
        return Err(DeviceError::Flash(e.to_string()));
    }
    progress(FlashProgress::Done);
    restart_into_app(&mut f)?;
    // Close the port so the restarted board's USB device is free to
    // re-enumerate (and nothing holds the old node open).
    drop(f);
    let info = wait_for_firmware(port, serial_number.as_deref(), BOOT_CONFIRM_TIMEOUT);
    match info {
        Some(i) if i.env == "waveshare_amoled_216" => Ok(i),
        found => Err(DeviceError::NotConfirmed { expected: "waveshare_amoled_216".into(), found }),
    }
}

/// `RTC_CNTL_OPTION1_REG` on the ESP32-S3 and its `FORCE_DOWNLOAD_BOOT` bit.
const S3_RTC_CNTL_OPTION1: u32 = 0x6000_812C;
const S3_FORCE_DOWNLOAD_BOOT: u32 = 0x1;

/// Leave the flasher stub and boot the new app, with a single reset.
///
/// The reset is the USB-Serial-JTAG hard reset: an RTS pulse with DTR low,
/// which the chip's USB-Serial-JTAG controller turns into a chip-wide
/// digital reset (reset reason `USB_UART_CHIP_RESET`). That is esptool's
/// default `--after hard-reset` for both the S3 and the C6 on this port and
/// is how the board recovers when it is reset by hand. It reinitializes the
/// whole digital system, the Bluetooth controller and modem included; the
/// app redoes PHY/RF calibration on boot.
///
/// Not the RTC watchdog reset (`--after watchdog-reset`): esptool only uses
/// it on the S3 for USB-OTG, espflash doesn't support it on the C6, and
/// esptool notes it can make the C6's USB-Serial-JTAG port disappear.
///
/// Exactly once matters: `Flasher::write_bins_to_flash` with the default
/// `ResetAfterOperation::HardReset` already pulses RTS when the write ends;
/// a second `reset_after` right after it lands a reset ~200 ms into the new
/// firmware's first boot.
///
/// On the S3, `FORCE_DOWNLOAD_BOOT` is cleared first, as esptool's
/// `ESP32S3ROM.hard_reset` does, so the reset can't fall back into the ROM
/// downloader (espressif/arduino-esp32#6762).
fn restart_into_app(f: &mut Flasher) -> Result<(), DeviceError> {
    if f.chip() == Chip::Esp32s3 {
        if let Err(e) = f.connection().write_reg(S3_RTC_CNTL_OPTION1, 0, Some(S3_FORCE_DOWNLOAD_BOOT)) {
            log::debug!("could not clear FORCE_DOWNLOAD_BOOT: {e}");
        }
    }
    f.connection().reset().map_err(|e| DeviceError::Flash(e.to_string()))
}

/// Where the board is now: the port with its USB serial number (the chip
/// MAC on USB-Serial-JTAG) if it re-enumerated elsewhere, else the old path
/// if it's back.
pub fn locate_port(ports: &[EspPort], path: &str, serial_number: Option<&str>) -> Option<String> {
    serial_number
        .and_then(|sn| ports.iter().find(|p| p.serial_number.as_deref() == Some(sn)))
        .or_else(|| ports.iter().find(|p| p.path == path))
        .map(|p| p.path.clone())
}

/// Wait for a board that was just reset to show up again and answer `info`.
/// `None` if it doesn't within `timeout`.
pub fn wait_for_firmware(path: &str, serial_number: Option<&str>, timeout: Duration) -> Option<FirmwareInfo> {
    let deadline = Instant::now() + timeout;
    // Give the reset and the USB re-enumeration a head start.
    std::thread::sleep(Duration::from_millis(500));
    while Instant::now() < deadline {
        match locate_port(&list_ports(), path, serial_number) {
            Some(p) => match probe_info(&p, Duration::from_millis(1500)) {
                Ok(Some(info)) => return Some(info),
                Ok(None) => log::debug!("waiting for {p}: no `info` answer yet"),
                // Still enumerating, or briefly held by ModemManager & co.
                Err(e) => log::debug!("waiting for {p}: {e}"),
            },
            None => log::debug!("waiting for {path}: not enumerated yet"),
        }
        std::thread::sleep(Duration::from_millis(400));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serial_scan_preserves_utf8_across_packet_boundaries() {
        struct Split(&'static [u8]);
        impl Read for Split {
            fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
                self.0.read(&mut buf[..1])
            }
        }
        impl Write for Split {
            fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
                Ok(bytes.len())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        let mut cable = Split("{\"ok\":true,\"network\":\"Café 🌅\"}\n".as_bytes());
        let reply = serial_exchange(&mut cable, "poll-id board", "ok", Duration::from_secs(1)).unwrap().unwrap();
        assert_eq!(reply["network"], "Café 🌅");
    }

    #[test]
    fn a_delayed_usb_reply_can_be_released_without_replaying_a_payload() {
        #[derive(Default)]
        struct Cable {
            writes: Vec<u8>,
            read_count: usize,
        }
        impl Write for Cable {
            fn write(&mut self, data: &[u8]) -> std::io::Result<usize> {
                self.writes.extend_from_slice(data);
                Ok(data.len())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        impl Read for Cable {
            fn read(&mut self, mut buf: &mut [u8]) -> std::io::Result<usize> {
                self.read_count += 1;
                if self.read_count == 1 {
                    return Err(std::io::ErrorKind::TimedOut.into());
                }
                if self.writes.ends_with(b"\ninfo\n") {
                    return buf.write(b"{\"usb\":1,\"env\":\"waveshare_amoled_216\"}\n{\"usb\":true,\"ok\":true}\n");
                }
                Err(std::io::ErrorKind::BrokenPipe.into())
            }
        }
        let mut port = Cable::default();
        let reply = serial_exchange(&mut port, "{\"wc\":[]}", "ok", Duration::from_secs(1)).unwrap().unwrap();
        assert_eq!(reply["usb"], true);
        assert_eq!(port.writes, b"\n{\"wc\":[]}\n\ninfo\n");
    }

    fn entry(kind: u8, subtype: u8, off: u32, size: u32) -> Vec<u8> {
        let mut e = vec![0xAA, 0x50, kind, subtype];
        e.extend(off.to_le_bytes());
        e.extend(size.to_le_bytes());
        e.resize(32, 0);
        e
    }

    #[test]
    #[allow(clippy::single_range_in_vec_init)]
    fn nvs_is_left_out_of_the_write() {
        // Default 8 MB layout: nvs 0x9000+0x5000, otadata, app0.
        let mut image = vec![0xFF; 0x20000];
        let table =
            [entry(1, 2, 0x9000, 0x5000), entry(1, 0, 0xE000, 0x2000), entry(0, 0x10, 0x10000, 0x330000)].concat();
        image[PARTITION_TABLE..PARTITION_TABLE + table.len()].copy_from_slice(&table);
        let keep = preserved_ranges(&image);
        assert_eq!(keep, vec![0x9000..0xE000]);
        assert_eq!(write_segments(image.len(), &keep), vec![0..0x9000, 0xE000..0x20000]);
    }

    #[test]
    fn the_app_image_starts_at_the_first_app_partition() {
        let mut image = vec![0xFF; 0x10000];
        let table =
            [entry(1, 2, 0x9000, 0x5000), entry(1, 0, 0xE000, 0x2000), entry(0, 0x10, 0x10000, 0x330000)].concat();
        image[PARTITION_TABLE..PARTITION_TABLE + table.len()].copy_from_slice(&table);
        assert_eq!(app_image(&image), None, "nothing past the table yet");
        image.extend([APP_IMAGE_MAGIC, 7, 2, 0x20]);
        assert_eq!(app_image(&image), Some(&[APP_IMAGE_MAGIC, 7, 2, 0x20][..]));
        image[0x10000] = 0xFF;
        assert_eq!(app_image(&image), None, "not an app image there");
        assert_eq!(app_image(&[0xFF; 0x9000]), None, "no partition table");
        assert_eq!(app_image(&[]), None);
    }

    #[test]
    fn an_image_without_a_partition_table_is_written_whole() {
        let image = vec![0xFF; 0x10000];
        assert!(preserved_ranges(&image).is_empty());
        assert_eq!(write_segments(image.len(), &[]), vec![0..0x10000]);
    }

    #[test]
    #[allow(clippy::single_range_in_vec_init)]
    fn a_short_image_stops_before_nvs() {
        assert_eq!(write_segments(0x9000, &[0x9000..0xE000]), vec![0..0x9000]);
        assert_eq!(write_segments(0xA000, &[0x9000..0xE000]), vec![0..0x9000]);
    }

    #[test]
    fn finds_the_reply_among_chatter() {
        let out = "boot...\n{\"ready\":true}\nunpair\nBLE: bonds cleared\n{\"unpair\":true}\n";
        let v = find_json_with(out, "unpair").unwrap();
        assert_eq!(v["unpair"], true);
        assert!(find_json_with("{\"unpair\":tr", "unpair").is_none(), "partial line ignored");
    }

    #[test]
    fn info_parsing() {
        let out = "ESP-ROM:esp32s3\n{\"ready\":true}\nBLE: init complete\n{\"env\":\"waveshare_amoled_18\",\"ver\":\"1.9.0\",\"rev\":\"co5300\",\"link\":\"ble\"}\r\n";
        let i = parse_info_output(out).unwrap();
        assert_eq!(
            i,
            FirmwareInfo {
                env: "waveshare_amoled_18".into(),
                ver: "1.9.0".into(),
                rev: "co5300".into(),
                link: "ble".into()
            }
        );
        assert!(parse_info_output("{\"ready\":true}\n").is_none());
        assert!(parse_info_output("garbage {\"env\":").is_none());
        assert_eq!(parse_info_output("x {\"env\":\"a\",\"ver\":\"1\",\"rev\":2}").unwrap().rev, "2");
    }

    #[test]
    fn port_found_again_after_reset() {
        let port = |path: &str, sn: &str| EspPort {
            path: path.into(),
            vid: ESPRESSIF_VID,
            pid: USB_JTAG_PID,
            serial_number: Some(sn.into()),
        };
        let ports = [port("/dev/ttyACM0", "AA:AA"), port("/dev/ttyACM1", "BB:BB")];
        assert_eq!(locate_port(&ports, "/dev/ttyACM0", Some("BB:BB")).as_deref(), Some("/dev/ttyACM1"));
        assert_eq!(locate_port(&ports, "/dev/ttyACM0", None).as_deref(), Some("/dev/ttyACM0"));
        assert_eq!(locate_port(&ports, "/dev/ttyACM0", Some("CC:CC")).as_deref(), Some("/dev/ttyACM0"));
        assert_eq!(locate_port(&ports[1..], "/dev/ttyACM0", Some("CC:CC")), None);
        assert_eq!(locate_port(&[], "/dev/ttyACM0", Some("AA:AA")), None);
    }

    #[test]
    fn unconfirmed_flash_copy() {
        let e = DeviceError::NotConfirmed { expected: "waveshare_amoled_216".into(), found: None };
        assert!(e.to_string().starts_with("The firmware was written, but the board didn't answer"));
        let info = FirmwareInfo {
            env: "waveshare_amoled_18".into(),
            ver: "1.0".into(),
            rev: String::new(),
            link: String::new(),
        };
        let e = DeviceError::NotConfirmed { expected: "waveshare_amoled_216".into(), found: Some(info) };
        assert!(e.to_string().contains("waveshare_amoled_18 firmware instead of waveshare_amoled_216"));
    }

    #[test]
    fn chip_names() {
        assert_eq!(chip_id(Chip::Esp32s3), "esp32s3");
        assert_eq!(chip_id(Chip::Esp32c6), "esp32c6");
    }
    #[test]
    fn error_copy() {
        assert_eq!(pretty_chip("esp32s3"), "ESP32-S3");
        assert_eq!(pretty_chip("esp32"), "ESP32");
        let e = DeviceError::WrongChip { found: "esp32c6".into(), expected: "esp32s3".into() };
        assert_eq!(
            e.to_string(),
            "This board has an ESP32-C6, but that firmware is for an ESP32-S3. Connect the AMOLED 2.16."
        );
        let p = DeviceError::PermissionDenied { port: "/dev/ttyACM0".into() }.to_string();
        // Only Linux has a group to join; elsewhere the message names the port.

        assert_eq!(p, "Permission denied for /dev/ttyACM0.");
    }
}
