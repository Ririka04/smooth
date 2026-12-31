//! Wireless device battery models, 2.4 GHz HID/Pipe protocol parsers, and merge/cache logic.

use crate::bluetooth::{Bluetooth, DeviceKind};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Protocol {
    Bluetooth,
    Usb24G,
    Wired,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PowerState {
    Battery(u8),
    Charging,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BatteryTier {
    Charging,
    High,
    Mid,
    Low,
}

pub fn tier(power: PowerState) -> BatteryTier {
    match power {
        PowerState::Charging => BatteryTier::Charging,
        PowerState::Battery(p) if p > 50 => BatteryTier::High,
        PowerState::Battery(p) if p > 20 => BatteryTier::Mid,
        PowerState::Battery(_) => BatteryTier::Low,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReadingState {
    Level(u8),
    Charging,
    Sleeping,
    Offline,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HidReading {
    pub id: String,
    pub name: String,
    pub kind: DeviceKind,
    pub transport: Protocol,
    pub state: ReadingState,
    pub physical: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WiredHit {
    pub id: Option<String>,
    pub vid: u16,
    pub pid: u16,
    pub name: String,
    pub kind: DeviceKind,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WirelessDevice {
    pub id: String,
    pub name: String,
    pub kind: DeviceKind,
    pub protocol: Protocol,
    pub power: PowerState,
    pub cached: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct WiredRule {
    pub vid: u16,
    pub pid: u16,
    pub name: String,
    pub kind: String,
}

pub struct BuiltinWired {
    pub vid: u16,
    pub pid: u16,
    pub id: &'static str,
    pub name: &'static str,
    pub kind: DeviceKind,
}

pub const BUILTIN_WIRED_RULES: &[BuiltinWired] = &[
    BuiltinWired { vid: 0x0738, pid: 0xA09F, id: "fuhlen:g90w", name: "Fuhlen G90W Pro", kind: DeviceKind::Mouse },
    BuiltinWired { vid: 0x258A, pid: 0x010C, id: "leobog:hi98", name: "LEOBOG HI98C Pro", kind: DeviceKind::Keyboard },
];

pub fn parse_kind(s: &str) -> DeviceKind {
    match s.trim().to_ascii_lowercase().as_str() {
        "mouse" => DeviceKind::Mouse,
        "keyboard" => DeviceKind::Keyboard,
        "headphones" | "headset" => DeviceKind::Headphones,
        "gamepad" | "controller" => DeviceKind::Gamepad,
        "speaker" => DeviceKind::Speaker,
        "phone" => DeviceKind::Phone,
        _ => DeviceKind::Other,
    }
}

pub fn classify_kind(kind: DeviceKind, name: &str) -> DeviceKind {
    if kind != DeviceKind::Other {
        return kind;
    }
    let n = name.to_ascii_lowercase();
    if ["mouse", "g90w", "superlight", "viper", "deathadder"].iter().any(|k| n.contains(k)) {
        DeviceKind::Mouse
    } else if ["keyboard", "hi98", "hi75", "keychron", "leobog", "aula"].iter().any(|k| n.contains(k)) {
        DeviceKind::Keyboard
    } else if ["headset", "headphone", "buds", "airpods", "ear", "xm4", "xm5", "wh-", "wf-"].iter().any(|k| n.contains(k)) {
        DeviceKind::Headphones
    } else if ["gamepad", "controller", "direwolf", "flydigi", "xbox", "dualsense", "dualshock"].iter().any(|k| n.contains(k)) {
        DeviceKind::Gamepad
    } else if ["speaker", "soundbar", "jbl", "marshall"].iter().any(|k| n.contains(k)) {
        DeviceKind::Speaker
    } else if ["phone", "iphone", "pixel", "galaxy"].iter().any(|k| n.contains(k)) {
        DeviceKind::Phone
    } else {
        DeviceKind::Other
    }
}

pub fn normalize_name(s: &str) -> String {
    s.chars().filter(|c| c.is_ascii_alphanumeric()).map(|c| c.to_ascii_lowercase()).collect()
}

#[derive(Clone, Debug, Default)]
pub struct CachedEntry {
    pub percent: u8,
    pub name: String,
    pub kind: DeviceKind,
    pub physical: String,
    pub seen_at: i64,
    pub missing_count: u32,
    pub missing_since: Option<i64>,
}

#[derive(Clone, Debug, Default)]
pub struct WirelessCache {
    pub entries: HashMap<String, CachedEntry>,
}

impl WirelessCache {
    pub const SLEEP_GRACE_SECS: i64 = 60;
    pub const MISSING_GRACE_SECS: i64 = 60;
    pub const MISSING_MIN_POLLS: u32 = 2;
}

/// Fuhlen G90W Pro (2.4 GHz receiver `0738:A0AF`, `UsagePage 0xFF00`, 33-byte reports).
pub mod fuhlen {
    use super::ReadingState;

    pub const VID: u16 = 0x0738;
    pub const PID: u16 = 0xA0AF;
    pub const USAGE_PAGE: u16 = 0xFF00;
    pub const REPORT_LEN: usize = 33;

    pub fn calc_checksum(buf: &[u8]) -> u8 {
        let sum: u32 = buf.iter().take(30).map(|&b| b as u32).sum();
        (!sum & 0xFF) as u8
    }

    pub fn query_packet() -> [u8; REPORT_LEN] {
        let mut cmd = [0u8; REPORT_LEN];
        cmd[0] = 0x00;
        cmd[1] = 0x0A;
        cmd[2] = 0xAA;
        cmd[3] = 0xFF;
        cmd[4] = 0xDD;
        cmd[32] = calc_checksum(&cmd);
        cmd
    }

    pub fn parse_reply(rx: &[u8]) -> Option<ReadingState> {
        let off = if rx.len() >= 33 && rx[0] == 0x00 { 1 } else { 0 };
        if rx.len() < off + 8 || rx[off + 1] != 0xAA || rx[off + 2] != 0xFF || rx[off + 3] != 0xDD {
            return None;
        }
        let raw = rx[off + 4];
        if raw == 0 {
            Some(ReadingState::Sleeping)
        } else {
            let pct = raw.clamp(1, 100);
            Some(ReadingState::Level(pct))
        }
    }
}

/// LEOBOG HI98 / HI98C Pro (2.4 GHz receiver `3554:FA09`, `UsagePage 0xFF02`, `Usage 0x0002`, 20-byte reports).
pub mod leobog {
    use super::ReadingState;

    pub const VID: u16 = 0x3554;
    pub const PID: u16 = 0xFA09;
    pub const USAGE_PAGE: u16 = 0xFF02;
    pub const USAGE: u16 = 0x0002;
    pub const REPORT_LEN: usize = 20;

    pub fn query_packet() -> [u8; REPORT_LEN] {
        let mut cmd = [0u8; REPORT_LEN];
        cmd[0] = 0x13;
        cmd[1] = 0x4A;
        cmd[2] = 0x01;
        cmd[19] = cmd[..19].iter().fold(0u8, |a, &b| a.wrapping_add(b));
        cmd
    }

    pub fn parse_reply(rx: &[u8]) -> Option<ReadingState> {
        if rx.len() < REPORT_LEN {
            return None;
        }
        if rx[0] != 0x13 || rx[1] != 0x4A || rx[2] != 0x01 || rx[3] != 0x00 || rx[4] != 0x02 {
            return None;
        }
        let percent = rx[5];
        if percent > 100 {
            return None;
        }
        let sum = rx[..19].iter().fold(0u8, |a, &b| a.wrapping_add(b));
        if sum != rx[19] {
            return None;
        }
        if rx[6] == 0x10 {
            Some(ReadingState::Charging)
        } else {
            Some(ReadingState::Level(percent))
        }
    }
}

/// Flydigi Direwolf 4 (Direct HID `37D7:2414` / `37D7:2601` / `045E:028E` + Space Station Named Pipe `fcs.sock`).
pub mod flydigi {
    use super::{HidReading, Protocol, ReadingState};
    use crate::bluetooth::DeviceKind;

    pub const DINPUT_PIDS: &[(u16, u16)] = &[(0x37D7, 0x2414), (0x37D7, 0x2601)];
    pub const XINPUT_VID: u16 = 0x045E;
    pub const XINPUT_PID: u16 = 0x028E;
    pub const IGNORED_VID_PID: (u16, u16) = (0x04B4, 0x2412);

    pub const USAGE_PAGE: u16 = 0xFFA0;
    pub const MAX_USAGE: u16 = 0x0001;
    pub const MIN_IN_LEN: usize = 12;
    pub const MIN_OUT_LEN: usize = 6;

    pub const CMD_ARCH: u8 = 0x07;
    pub const CMD_INFO: u8 = 0x01;
    pub const DIREWOLF4_MODELS: &[u8] = &[132, 146, 147, 148, 151];

    pub const STATION_HEADER: &[u8] = b"FDG_PROTOCOL\n";
    pub const STATION_REQ: &[u8] = &[
        0x46, 0x44, 0x47, 0x5F, 0x50, 0x52, 0x4F, 0x54, 0x4F, 0x43, 0x4F, 0x4C, 0x0A, // "FDG_PROTOCOL\n"
        0x05, 0x00, 0x00, 0x00, // len = 5 (i32 LE)
        0x08, 0x81, 0x20, // cmdId = 4097
        0x1A, 0x00, // getConnectedDeviceParam = {}
    ];
    pub const MAX_FRAME_LEN: usize = 1 << 20;

    pub fn is_supported_vid_pid(vid: u16, pid: u16) -> bool {
        (vid, pid) != IGNORED_VID_PID && (DINPUT_PIDS.contains(&(vid, pid)) || (vid, pid) == (XINPUT_VID, XINPUT_PID))
    }

    pub fn build_cmd(cmd: u8, param: u8, out_len: usize) -> Vec<u8> {
        let mut buf = vec![0u8; out_len.max(MIN_OUT_LEN)];
        buf[0] = 0x00;
        buf[1] = 0x5A;
        buf[2] = 0xA5;
        buf[3] = cmd;
        buf[4] = param;
        buf
    }

    pub fn strip_frame(rx: &[u8], cmd: u8) -> Option<&[u8]> {
        let s = if rx.len() >= 3 && rx[0] != 0x5A && rx[1] == 0x5A && rx[2] == 0xA5 { &rx[1..] } else { rx };
        (s.len() >= 5 && s[0] == 0x5A && s[1] == 0xA5 && s[2] == cmd).then_some(s)
    }

    pub fn parse_arch(rx: &[u8]) -> Option<bool> {
        let r = strip_frame(rx, CMD_ARCH)?;
        Some(r[3] == 1 && r[4] == 0)
    }

    pub fn parse_info(rx: &[u8], new_arch: bool) -> Option<(Protocol, ReadingState)> {
        let r = strip_frame(rx, CMD_INFO)?;
        if r.len() < 12 {
            return None;
        }
        let o = if r[5] == 0 && r[4] != 0 { 4 } else { 5 };
        if r.len() <= o + 6 || !DIREWOLF4_MODELS.contains(&r[o]) {
            return None;
        }
        let power = r[o + 6];
        let status = power >> 4;
        let level = power & 0x0F;
        if status > 2 || level > 5 {
            return None;
        }
        let conn = r[o + 1];
        let transport = if (new_arch && conn == 1) || (!new_arch && conn == 2) { Protocol::Usb24G } else { Protocol::Wired };
        let state = if status == 1 || transport == Protocol::Wired {
            ReadingState::Charging
        } else if status == 2 {
            ReadingState::Level(100)
        } else {
            ReadingState::Level(level * 20)
        };
        Some((transport, state))
    }

    pub fn take_station_frame(buf: &mut Vec<u8>) -> Option<Vec<u8>> {
        let nl = buf.iter().position(|&b| b == b'\n')?;
        let header_end = nl + 1;
        if buf.len() < header_end + 4 {
            return None;
        }
        let len_bytes: [u8; 4] = buf[header_end..header_end + 4].try_into().ok()?;
        let raw_len = i32::from_le_bytes(len_bytes);
        if raw_len < 0 || (raw_len as usize) > MAX_FRAME_LEN {
            buf.drain(..header_end + 4);
            return None;
        }
        let payload_len = raw_len as usize;
        let total = (header_end + 4).checked_add(payload_len)?;
        if buf.len() < total {
            return None;
        }
        let payload = buf[header_end + 4..total].to_vec();
        buf.drain(..total);
        Some(payload)
    }

    fn read_varint(data: &[u8], pos: &mut usize) -> Option<u64> {
        let mut val = 0u64;
        let mut shift = 0u32;
        while *pos < data.len() {
            let b = data[*pos];
            *pos += 1;
            val |= ((b & 0x7F) as u64).checked_shl(shift)?;
            if b & 0x80 == 0 {
                return Some(val);
            }
            shift += 7;
            if shift >= 64 {
                return None;
            }
        }
        None
    }

    fn skip_field(data: &[u8], pos: &mut usize, wire: u64) -> Option<()> {
        match wire {
            0 => {
                read_varint(data, pos)?;
            }
            1 => {
                *pos = pos.checked_add(8)?;
            }
            2 => {
                let l = read_varint(data, pos)? as usize;
                *pos = pos.checked_add(l)?;
            }
            5 => {
                *pos = pos.checked_add(4)?;
            }
            _ => return None,
        }
        (*pos <= data.len()).then_some(())
    }

    fn read_bytes<'a>(data: &'a [u8], pos: &mut usize) -> Option<&'a [u8]> {
        let l = read_varint(data, pos)? as usize;
        let end = pos.checked_add(l)?;
        if end > data.len() {
            return None;
        }
        let out = &data[*pos..end];
        *pos = end;
        Some(out)
    }

    fn parse_device_info(data: &[u8]) -> Option<HidReading> {
        let mut pos = 0;
        let mut product_name = String::new();
        let mut category = 0u64;
        let mut connect_type = 0u64;
        let mut uid = String::new();
        let mut is_connected = 0u64;
        let mut battery = 0u64;
        let mut vid = 0u64;
        let mut pid = 0u64;

        while pos < data.len() {
            let tag = read_varint(data, &mut pos)?;
            let field = tag >> 3;
            let wire = tag & 7;
            match (field, wire) {
                (1, 2) => product_name = String::from_utf8_lossy(read_bytes(data, &mut pos)?).into_owned(),
                (2, 0) => category = read_varint(data, &mut pos)?,
                (3, 0) => connect_type = read_varint(data, &mut pos)?,
                (7, 2) => uid = String::from_utf8_lossy(read_bytes(data, &mut pos)?).into_owned(),
                (8, 0) => is_connected = read_varint(data, &mut pos)?,
                (9, 0) => battery = read_varint(data, &mut pos)?,
                (11, 0) => vid = read_varint(data, &mut pos)?,
                (12, 0) => pid = read_varint(data, &mut pos)?,
                _ => skip_field(data, &mut pos, wire)?,
            }
        }

        if category != 1 || is_connected == 0 || vid != XINPUT_VID as u64 || pid != XINPUT_PID as u64 {
            return None;
        }
        let transport = match connect_type {
            1 => Protocol::Wired,
            3 => Protocol::Bluetooth,
            _ => Protocol::Usb24G,
        };
        let state = if connect_type == 1 || battery == 6 {
            ReadingState::Charging
        } else if (1..=5).contains(&battery) {
            ReadingState::Level((battery as u8) * 20)
        } else {
            return None;
        };
        let name = clean_station_name(&product_name);
        let id = if uid.is_empty() { "flydigi:direwolf4".into() } else { format!("flydigi:station:{uid}") };
        Some(HidReading { id, name, kind: DeviceKind::Gamepad, transport, state, physical: uid })
    }

    fn clean_station_name(raw: &str) -> String {
        let trimmed = raw.trim();
        let inner = trimmed.strip_prefix("Controller (").and_then(|s| s.strip_suffix(')')).unwrap_or(trimmed);
        if inner.is_empty() {
            "Flydigi Direwolf 4".into()
        } else {
            inner.to_string()
        }
    }

    pub fn parse_station_reply(payload: &[u8]) -> Option<Vec<HidReading>> {
        let mut pos = 0;
        let mut cmd_id = 0u64;
        let mut list_bytes: Option<&[u8]> = None;

        while pos < payload.len() {
            let tag = read_varint(payload, &mut pos)?;
            let field = tag >> 3;
            let wire = tag & 7;
            match (field, wire) {
                (1, 0) => cmd_id = read_varint(payload, &mut pos)?,
                (5, 2) => list_bytes = Some(read_bytes(payload, &mut pos)?),
                _ => skip_field(payload, &mut pos, wire)?,
            }
        }
        if cmd_id != 4097 {
            return None;
        }
        let mut out = Vec::new();
        if let Some(list) = list_bytes {
            let mut lpos = 0;
            while lpos < list.len() {
                let tag = read_varint(list, &mut lpos)?;
                let field = tag >> 3;
                let wire = tag & 7;
                if field == 1 && wire == 2 {
                    if let Some(dev) = parse_device_info(read_bytes(list, &mut lpos)?) {
                        out.push(dev);
                    }
                } else {
                    skip_field(list, &mut lpos, wire)?;
                }
            }
        }
        Some(out)
    }
}

fn kind_rank(k: DeviceKind) -> u8 {
    match k {
        DeviceKind::Mouse => 0,
        DeviceKind::Keyboard => 1,
        DeviceKind::Headphones => 2,
        DeviceKind::Gamepad => 3,
        DeviceKind::Speaker => 4,
        DeviceKind::Phone => 5,
        DeviceKind::Other => 6,
    }
}

/// Merge Bluetooth devices, 2.4GHz HID readings, and wired USB charging hits into a deduplicated, sorted list.
pub fn merge_devices(bt: &[Bluetooth], hid: &[HidReading], wired: &[WiredHit], cache: &mut WirelessCache, names: &BTreeMap<String, String>, now_secs: i64) -> Vec<WirelessDevice> {
    let mut seen_ids = std::collections::HashSet::new();
    let mut seen_names = std::collections::HashSet::new();
    let mut out = Vec::new();

    // Update cache missing counters for receivers not present in this poll.
    let present_hid_ids: std::collections::HashSet<&str> = hid.iter().map(|h| h.id.as_str()).collect();
    let present_wired_ids: std::collections::HashSet<&str> = wired.iter().filter_map(|w| w.id.as_deref()).collect();
    let mut to_remove = Vec::new();
    for (id, entry) in &mut cache.entries {
        if !present_hid_ids.contains(id.as_str()) && !present_wired_ids.contains(id.as_str()) {
            entry.missing_count = entry.missing_count.saturating_add(1);
            let since = *entry.missing_since.get_or_insert(now_secs);
            if entry.missing_count >= WirelessCache::MISSING_MIN_POLLS && now_secs - since >= WirelessCache::MISSING_GRACE_SECS {
                to_remove.push(id.clone());
            }
        } else {
            entry.missing_count = 0;
            entry.missing_since = None;
        }
    }
    for id in to_remove {
        cache.entries.remove(&id);
    }

    // 1. Wired USB hits take highest priority (Option 1: explicit rules + paired BT name match).
    for w in wired {
        let id = w.id.clone().unwrap_or_else(|| format!("wired:{:04x}:{:04x}", w.vid, w.pid));
        let key = format!("{:04X}:{:04X}", w.vid, w.pid);
        let name = names.get(&key).cloned().unwrap_or_else(|| w.name.clone());
        let norm = normalize_name(&name);
        if seen_ids.insert(id.clone()) {
            if !norm.is_empty() {
                seen_names.insert(norm);
            }
            out.push(WirelessDevice { id, name, kind: classify_kind(w.kind, &w.name), protocol: Protocol::Wired, power: PowerState::Charging, cached: false });
        }
    }

    // 2. Connected Bluetooth devices with a known battery (or matched above as wired).
    let connected_bt_norms: Vec<String> = bt.iter().filter(|d| d.connected).map(|d| normalize_name(&d.name)).collect();
    for d in bt.iter().filter(|d| d.connected) {
        let norm = normalize_name(&d.name);
        if !norm.is_empty() && seen_names.contains(&norm) {
            continue;
        }
        let Some(pct) = d.battery else { continue };
        let id = if d.container != 0 { format!("bt:{:032x}", d.container) } else { format!("bt:{norm}") };
        if seen_ids.insert(id.clone()) {
            if !norm.is_empty() {
                seen_names.insert(norm);
            }
            out.push(WirelessDevice { id, name: d.name.clone(), kind: classify_kind(d.kind, &d.name), protocol: Protocol::Bluetooth, power: PowerState::Battery(pct.min(100)), cached: false });
        }
    }

    // 3. 2.4 GHz HID readings (with BT preference for LEOBOG & sleep cache fallback).
    for h in hid {
        if seen_ids.contains(&h.id) {
            continue;
        }
        let norm = normalize_name(&h.name);
        // BR-05: If keyboard is connected over Bluetooth, prefer Bluetooth channel over 2.4G receiver query.
        if h.id == "leobog:hi98" && connected_bt_norms.iter().any(|n| n.contains("hi98") || n.contains("hi75")) {
            continue;
        }
        if !norm.is_empty() && seen_names.contains(&norm) {
            continue;
        }

        let (power, cached) = match h.state {
            ReadingState::Charging => (PowerState::Charging, false),
            ReadingState::Level(pct) => {
                let pct = pct.min(100);
                cache
                    .entries
                    .insert(h.id.clone(), CachedEntry { percent: pct, name: h.name.clone(), kind: h.kind, physical: h.physical.clone(), seen_at: now_secs, missing_count: 0, missing_since: None });
                (PowerState::Battery(pct), false)
            }
            ReadingState::Sleeping => {
                let Some(entry) = cache.entries.get(&h.id).filter(|e| e.physical.is_empty() || h.physical.is_empty() || e.physical == h.physical) else {
                    continue;
                };
                (PowerState::Battery(entry.percent), true)
            }
            ReadingState::Offline => continue,
        };

        seen_ids.insert(h.id.clone());
        let vp_key = match h.id.as_str() {
            "leobog:hi98" => Some("3554:FA09"),
            "fuhlen:g90w" => Some("0738:A0AF"),
            _ => None,
        };
        let display_name = names.get(&h.id).or_else(|| vp_key.and_then(|k| names.get(k))).cloned().unwrap_or_else(|| h.name.clone());
        if !norm.is_empty() {
            seen_names.insert(norm);
        }
        out.push(WirelessDevice { id: h.id.clone(), name: display_name, kind: classify_kind(h.kind, &h.name), protocol: h.transport, power, cached });
    }

    out.sort_by(|a, b| kind_rank(a.kind).cmp(&kind_rank(b.kind)).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fuhlen_query_and_reply_golden_vectors() {
        let q = fuhlen::query_packet();
        assert_eq!(q.len(), 33);
        assert_eq!(&q[0..5], &[0x00, 0x0A, 0xAA, 0xFF, 0xDD]);
        assert_eq!(q[32], 0x6F);

        // Win32 33-byte RX with raw=83 -> 83% (direct percentage, matches BLE)
        let mut rx33 = [0u8; 33];
        rx33[1..6].copy_from_slice(&[0x0A, 0xAA, 0xFF, 0xDD, 0x53]);
        assert_eq!(fuhlen::parse_reply(&rx33), Some(ReadingState::Level(83)));

        // Live hardware vector: raw=0x57 (87) -> 87%
        rx33[5] = 0x57;
        assert_eq!(fuhlen::parse_reply(&rx33), Some(ReadingState::Level(87)));

        // hidapi 32-byte RX (Report ID stripped) with raw=100 -> 100%
        let mut rx32 = [0u8; 32];
        rx32[0..5].copy_from_slice(&[0x0A, 0xAA, 0xFF, 0xDD, 100]);
        assert_eq!(fuhlen::parse_reply(&rx32), Some(ReadingState::Level(100)));

        // >100 clamped to 100%
        rx32[4] = 105;
        assert_eq!(fuhlen::parse_reply(&rx32), Some(ReadingState::Level(100)));

        // raw=0 -> Sleeping
        rx33[5] = 0;
        assert_eq!(fuhlen::parse_reply(&rx33), Some(ReadingState::Sleeping));

        // Invalid header -> None
        rx33[2] = 0x00;
        assert_eq!(fuhlen::parse_reply(&rx33), None);
    }

    #[test]
    fn leobog_query_and_reply_golden_vectors() {
        let q = leobog::query_packet();
        assert_eq!(q.len(), 20);
        assert_eq!(&q[0..3], &[0x13, 0x4A, 0x01]);
        assert_eq!(q[19], 0x5E);

        let p100 = [0x13, 0x4A, 0x01, 0x00, 0x02, 0x64, 0x01, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0xC5];
        assert_eq!(leobog::parse_reply(&p100), Some(ReadingState::Level(100)));

        let p99 = [0x13, 0x4A, 0x01, 0x00, 0x02, 0x63, 0x01, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0xC4];
        assert_eq!(leobog::parse_reply(&p99), Some(ReadingState::Level(99)));

        // 100% + flags 0x10 MUST stay Charging (never Full)
        let charging = [0x13, 0x4A, 0x01, 0x00, 0x02, 0x64, 0x10, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0xD4];
        assert_eq!(leobog::parse_reply(&charging), Some(ReadingState::Charging));

        // > 100% rejected
        let over = [0x13, 0x4A, 0x01, 0x00, 0x02, 0x65, 0x01, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0xC6];
        assert_eq!(leobog::parse_reply(&over), None);

        // Bad checksum rejected
        let bad_sum = [0x13, 0x4A, 0x01, 0x00, 0x02, 0x64, 0x01, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x00];
        assert_eq!(leobog::parse_reply(&bad_sum), None);

        // Short packet rejected
        assert_eq!(leobog::parse_reply(&[0x13, 0x4A, 0x01, 0x00, 0x02]), None);
    }

    #[test]
    fn flydigi_hid_and_station_golden_vectors() {
        // DInput / Dongle (model 132 = 0x84, wireless, 80% discharging)
        let dinput = [0x5A, 0xA5, 0x01, 0x00, 0x00, 0x84, 0x01, 0x00, 0x00, 0x00, 0x00, 0x04, 0x00, 0x00, 0x00, 0x00];
        assert_eq!(flydigi::parse_info(&dinput, true), Some((Protocol::Usb24G, ReadingState::Level(80))));

        // XInput shifted 1 byte (model 146 = 0x92 at [4], [5]=0x00, 80% at [10])
        let xinput = [0x5A, 0xA5, 0x01, 0x10, 0x92, 0x00, 0x11, 0x22, 0x33, 0x44, 0x04, 0x00, 0x00];
        assert_eq!(flydigi::parse_info(&xinput, false), Some((Protocol::Wired, ReadingState::Charging)));

        // 0% battery is valid!
        let zero = [0x00, 0x5A, 0xA5, 0x01, 0x00, 0x00, 0x84, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00];
        assert_eq!(flydigi::parse_info(&zero, true), Some((Protocol::Usb24G, ReadingState::Level(0))));

        // Space Station Protobuf frame
        let mut dev = Vec::new();
        let pname = b"Controller (Flydigi Direwolf 4)";
        dev.push(0x0A);
        dev.push(pname.len() as u8);
        dev.extend_from_slice(pname);
        dev.extend_from_slice(&[0x10, 0x01, 0x18, 0x02, 0x3A, 0x08]);
        dev.extend_from_slice(b"383003E2");
        dev.extend_from_slice(&[0x40, 0x01, 0x48, 0x04, 0x58, 0xDE, 0x08, 0x60, 0x8E, 0x05]);

        let mut list = vec![0x0A, dev.len() as u8];
        list.extend_from_slice(&dev);

        let mut ipc = vec![0x08, 0x81, 0x20, 0x10, 0x01, 0x2A, list.len() as u8];
        ipc.extend_from_slice(&list);

        let mut stream = Vec::from(flydigi::STATION_HEADER);
        stream.extend_from_slice(&(ipc.len() as i32).to_le_bytes());
        stream.extend_from_slice(&ipc);

        let frame = flydigi::take_station_frame(&mut stream).unwrap();
        let parsed = flydigi::parse_station_reply(&frame).unwrap();
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].name, "Flydigi Direwolf 4");
        assert_eq!(parsed[0].transport, Protocol::Usb24G);
        assert_eq!(parsed[0].state, ReadingState::Level(80));
        assert_eq!(parsed[0].kind, DeviceKind::Gamepad);
    }

    #[test]
    fn merge_dedup_wired_charging_and_sleep_cache() {
        let mut cache = WirelessCache::default();
        let names = BTreeMap::new();
        let bt = vec![Bluetooth { name: "Sony WH-1000XM5".into(), connected: true, battery: Some(14), kind: DeviceKind::Headphones, container: 1, audio: true }];
        let hid = vec![HidReading {
            id: "fuhlen:g90w".into(),
            name: "Fuhlen G90W Pro".into(),
            kind: DeviceKind::Mouse,
            transport: Protocol::Usb24G,
            state: ReadingState::Level(97),
            physical: "usb1".into(),
        }];

        // Initial poll: mouse 97% + headset 14%
        let list = merge_devices(&bt, &hid, &[], &mut cache, &names, 100);
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].kind, DeviceKind::Mouse);
        assert_eq!(list[0].power, PowerState::Battery(97));
        assert_eq!(list[1].power, PowerState::Battery(14));
        assert_eq!(tier(list[1].power), BatteryTier::Low);

        // Mouse goes to sleep -> cached 97%
        let sleeping = vec![HidReading { state: ReadingState::Sleeping, ..hid[0].clone() }];
        let list = merge_devices(&bt, &sleeping, &[], &mut cache, &names, 120);
        assert_eq!(list[0].power, PowerState::Battery(97));
        assert!(list[0].cached);

        // Mouse plugged via Type-C (0738:A09F) -> single Charging entry
        let wired = vec![WiredHit { id: Some("fuhlen:g90w".into()), vid: 0x0738, pid: 0xA09F, name: "Fuhlen G90W Pro".into(), kind: DeviceKind::Mouse }];
        let list = merge_devices(&bt, &sleeping, &wired, &mut cache, &names, 130);
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].protocol, Protocol::Wired);
        assert_eq!(list[0].power, PowerState::Charging);
        assert_eq!(tier(list[0].power), BatteryTier::Charging);
    }

    #[test]
    fn battery_tiers_and_kind_classification() {
        assert_eq!(tier(PowerState::Charging), BatteryTier::Charging);
        assert_eq!(tier(PowerState::Battery(51)), BatteryTier::High);
        assert_eq!(tier(PowerState::Battery(50)), BatteryTier::Mid);
        assert_eq!(tier(PowerState::Battery(21)), BatteryTier::Mid);
        assert_eq!(tier(PowerState::Battery(20)), BatteryTier::Low);
        assert_eq!(tier(PowerState::Battery(0)), BatteryTier::Low);

        assert_eq!(classify_kind(DeviceKind::Other, "Keychron K2 Pro"), DeviceKind::Keyboard);
        assert_eq!(classify_kind(DeviceKind::Other, "Logitech G Pro X Superlight 2"), DeviceKind::Mouse);
        assert_eq!(classify_kind(DeviceKind::Other, "Sony WH-1000XM5"), DeviceKind::Headphones);
        assert_eq!(classify_kind(DeviceKind::Other, "Flydigi Direwolf 4"), DeviceKind::Gamepad);
    }
}
