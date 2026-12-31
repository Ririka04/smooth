//! Wireless 2.4 GHz HID/Pipe battery polling and wired USB charging detection.

use crate::Post;
use smooth_core::bluetooth::DeviceKind;
use smooth_core::wireless::{flydigi, fuhlen, leobog, normalize_name, parse_kind, HidReading, Protocol, ReadingState, WiredHit, WiredRule, BUILTIN_WIRED_RULES};
use std::collections::HashSet;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use windows::core::{HSTRING, PCWSTR};
use windows::Win32::Devices::DeviceAndDriverInstallation::{CM_Get_Device_Interface_ListW, CM_Get_Device_Interface_List_SizeW, CM_GET_DEVICE_INTERFACE_LIST_PRESENT, CR_SUCCESS};
use windows::Win32::Devices::HumanInterfaceDevice::{
    HidD_FlushQueue, HidD_FreePreparsedData, HidD_GetAttributes, HidD_GetHidGuid, HidD_GetPreparsedData, HidD_GetProductString, HidP_GetCaps, HIDD_ATTRIBUTES, HIDP_CAPS, PHIDP_PREPARSED_DATA,
};
use windows::Win32::Foundation::{CloseHandle, GENERIC_READ, GENERIC_WRITE, HANDLE, WAIT_OBJECT_0};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, ReadFile, WriteFile, FILE_ATTRIBUTE_NORMAL, FILE_FLAG_OVERLAPPED, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING, SECURITY_IDENTIFICATION, SECURITY_SQOS_PRESENT,
};
use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject};
use windows::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Snapshot {
    pub hid: Vec<HidReading>,
    pub wired: Vec<WiredHit>,
    pub updated_at: i64,
    pub any_charging: bool,
    pub any_sleeping: bool,
}

#[derive(Clone, Debug)]
pub enum Cmd {
    Poll { force: bool },
    Config { wired_rules: Vec<WiredRule>, bt_names: Vec<(String, DeviceKind)> },
    Stop,
}

#[derive(Clone, Debug)]
struct HidEntry {
    path: String,
    vid: u16,
    pid: u16,
    usage_page: u16,
    usage: u16,
    in_len: usize,
    out_len: usize,
    product: String,
}

struct HandleGuard(HANDLE);
impl Drop for HandleGuard {
    fn drop(&mut self) {
        if !self.0.is_invalid() && !self.0 .0.is_null() {
            unsafe {
                let _ = CloseHandle(self.0);
            }
        }
    }
}

struct PreparsedGuard(PHIDP_PREPARSED_DATA);
impl Drop for PreparsedGuard {
    fn drop(&mut self) {
        if self.0 .0 != 0 && self.0 .0 != -1 {
            unsafe {
                let _ = HidD_FreePreparsedData(self.0);
            }
        }
    }
}

fn unix_now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

fn enumerate_hid() -> Vec<HidEntry> {
    let guid = unsafe { HidD_GetHidGuid() };
    let mut len = 0u32;
    if unsafe { CM_Get_Device_Interface_List_SizeW(&mut len, &guid, PCWSTR::null(), CM_GET_DEVICE_INTERFACE_LIST_PRESENT) } != CR_SUCCESS || len == 0 {
        return Vec::new();
    }
    let mut buf = vec![0u16; len as usize];
    if unsafe { CM_Get_Device_Interface_ListW(&guid, PCWSTR::null(), &mut buf, CM_GET_DEVICE_INTERFACE_LIST_PRESENT) } != CR_SUCCESS {
        return Vec::new();
    }

    let mut out = Vec::new();
    for path in buf.split(|&c| c == 0).filter(|s| !s.is_empty()).map(String::from_utf16_lossy) {
        let Ok(h) = (unsafe { CreateFileW(&HSTRING::from(path.as_str()), 0, FILE_SHARE_READ | FILE_SHARE_WRITE, None, OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL, None) }) else {
            continue;
        };
        let _hg = HandleGuard(h);

        let mut attrs = HIDD_ATTRIBUTES { Size: size_of::<HIDD_ATTRIBUTES>() as u32, ..Default::default() };
        if !unsafe { HidD_GetAttributes(h, &mut attrs) } {
            continue;
        }

        let mut preparsed = PHIDP_PREPARSED_DATA::default();
        if !unsafe { HidD_GetPreparsedData(h, &mut preparsed) } {
            continue;
        }
        let _pg = PreparsedGuard(preparsed);

        let mut caps = HIDP_CAPS::default();
        if unsafe { HidP_GetCaps(preparsed, &mut caps) }.is_err() {
            continue;
        }

        let mut name_buf = [0u16; 128];
        let product = if unsafe { HidD_GetProductString(h, name_buf.as_mut_ptr().cast(), (name_buf.len() * 2) as u32) } {
            let end = name_buf.iter().position(|&c| c == 0).unwrap_or(name_buf.len());
            String::from_utf16_lossy(&name_buf[..end]).trim().to_string()
        } else {
            String::new()
        };

        out.push(HidEntry {
            path,
            vid: attrs.VendorID,
            pid: attrs.ProductID,
            usage_page: caps.UsagePage,
            usage: caps.Usage,
            in_len: caps.InputReportByteLength as usize,
            out_len: caps.OutputReportByteLength as usize,
            product,
        });
    }
    out
}

struct OverlappedIo(HANDLE);

impl Drop for OverlappedIo {
    fn drop(&mut self) {
        if !self.0.is_invalid() && !self.0 .0.is_null() {
            unsafe {
                let _ = CloseHandle(self.0);
            }
        }
    }
}

impl OverlappedIo {
    fn open_hid(path: &str) -> Option<Self> {
        let h = unsafe { CreateFileW(&HSTRING::from(path), (GENERIC_READ | GENERIC_WRITE).0, FILE_SHARE_READ | FILE_SHARE_WRITE, None, OPEN_EXISTING, FILE_FLAG_OVERLAPPED, None) }.ok()?;
        Some(Self(h))
    }

    fn open_pipe(path: &str) -> Option<Self> {
        let h = unsafe {
            CreateFileW(
                &HSTRING::from(path),
                (GENERIC_READ | GENERIC_WRITE).0,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                None,
                OPEN_EXISTING,
                FILE_FLAG_OVERLAPPED | SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION,
                None,
            )
        }
        .ok()?;
        Some(Self(h))
    }

    fn flush(&self) {
        unsafe {
            let _ = HidD_FlushQueue(self.0);
        }
    }

    fn write_timeout(&self, buf: &[u8], timeout_ms: u32) -> bool {
        let Ok(ev) = (unsafe { CreateEventW(None, true, false, None) }) else { return false };
        let _eg = HandleGuard(ev);
        let mut ov = OVERLAPPED { hEvent: ev, ..Default::default() };
        let mut written = 0u32;
        let res = unsafe { WriteFile(self.0, Some(buf), Some(&mut written), Some(&mut ov)) };
        if res.is_ok() {
            return true;
        }
        let wait = unsafe { WaitForSingleObject(ev, timeout_ms) };
        if wait != WAIT_OBJECT_0 {
            unsafe {
                let _ = CancelIoEx(self.0, Some(&ov));
            }
            return false;
        }
        unsafe { GetOverlappedResult(self.0, &ov, &mut written, false) }.is_ok()
    }

    fn read_timeout(&self, buf: &mut [u8], timeout_ms: u32) -> Option<usize> {
        let ev = unsafe { CreateEventW(None, true, false, None) }.ok()?;
        let _eg = HandleGuard(ev);
        let mut ov = OVERLAPPED { hEvent: ev, ..Default::default() };
        let mut read = 0u32;
        let res = unsafe { ReadFile(self.0, Some(buf), Some(&mut read), Some(&mut ov)) };
        if res.is_ok() {
            return Some(read as usize);
        }
        let wait = unsafe { WaitForSingleObject(ev, timeout_ms) };
        if wait != WAIT_OBJECT_0 {
            unsafe {
                let _ = CancelIoEx(self.0, Some(&ov));
            }
            return None;
        }
        if unsafe { GetOverlappedResult(self.0, &ov, &mut read, false) }.is_ok() {
            Some(read as usize)
        } else {
            None
        }
    }
}

fn poll_fuhlen(entries: &[HidEntry]) -> Option<HidReading> {
    let entry = entries.iter().find(|e| e.vid == fuhlen::VID && e.pid == fuhlen::PID && e.usage_page == fuhlen::USAGE_PAGE && e.in_len == fuhlen::REPORT_LEN && e.out_len == fuhlen::REPORT_LEN)?;

    let io = OverlappedIo::open_hid(&entry.path)?;
    let query = fuhlen::query_packet();
    if !io.write_timeout(&query, 400) {
        return Some(HidReading {
            id: "fuhlen:g90w".into(),
            name: "Fuhlen G90W Pro".into(),
            kind: DeviceKind::Mouse,
            transport: Protocol::Usb24G,
            state: ReadingState::Sleeping,
            physical: entry.path.clone(),
        });
    }
    std::thread::sleep(Duration::from_millis(80));

    let mut buf = [0u8; fuhlen::REPORT_LEN];
    let mut state = ReadingState::Sleeping;
    for _ in 0..3 {
        let Some(n) = io.read_timeout(&mut buf, 400) else { break };
        if let Some(parsed) = fuhlen::parse_reply(&buf[..n]) {
            state = parsed;
            break;
        }
    }
    Some(HidReading { id: "fuhlen:g90w".into(), name: "Fuhlen G90W Pro".into(), kind: DeviceKind::Mouse, transport: Protocol::Usb24G, state, physical: entry.path.clone() })
}

fn poll_leobog(entries: &[HidEntry]) -> Option<HidReading> {
    let entry = entries.iter().find(|e| {
        e.vid == leobog::VID && e.pid == leobog::PID && e.usage_page == leobog::USAGE_PAGE && e.usage == leobog::USAGE && e.in_len == leobog::REPORT_LEN && e.out_len == leobog::REPORT_LEN
    })?;

    let name = if entry.product.is_empty() { "LEOBOG HI98C Pro".into() } else { entry.product.clone() };
    let io = OverlappedIo::open_hid(&entry.path)?;
    io.flush();
    let query = leobog::query_packet();
    if !io.write_timeout(&query, 1600) {
        return Some(HidReading { id: "leobog:hi98".into(), name, kind: DeviceKind::Keyboard, transport: Protocol::Usb24G, state: ReadingState::Sleeping, physical: entry.path.clone() });
    }

    let deadline = Instant::now() + Duration::from_millis(1600);
    let mut buf = [0u8; leobog::REPORT_LEN];
    let mut state = ReadingState::Sleeping;
    loop {
        let rem = deadline.saturating_duration_since(Instant::now()).as_millis() as u32;
        if rem == 0 {
            break;
        }
        let Some(n) = io.read_timeout(&mut buf, rem) else { break };
        if let Some(parsed) = leobog::parse_reply(&buf[..n]) {
            state = parsed;
            break;
        }
    }

    Some(HidReading { id: "leobog:hi98".into(), name, kind: DeviceKind::Keyboard, transport: Protocol::Usb24G, state, physical: entry.path.clone() })
}

fn poll_flydigi(entries: &[HidEntry]) -> Option<HidReading> {
    let hid_target = entries.iter().find(|e| {
        flydigi::is_supported_vid_pid(e.vid, e.pid) && e.usage_page == flydigi::USAGE_PAGE && e.usage <= flydigi::MAX_USAGE && e.in_len >= flydigi::MIN_IN_LEN && e.out_len >= flydigi::MIN_OUT_LEN
    });

    if let Some(entry) = hid_target {
        if let Some(io) = OverlappedIo::open_hid(&entry.path) {
            io.flush();
            let arch_cmd = flydigi::build_cmd(flydigi::CMD_ARCH, 0x00, entry.out_len);
            let mut new_arch = false;
            if io.write_timeout(&arch_cmd, 800) {
                let mut rx = vec![0u8; entry.in_len.max(32)];
                let deadline = Instant::now() + Duration::from_millis(800);
                while let Some(rem) = deadline.checked_duration_since(Instant::now()).map(|d| d.as_millis() as u32).filter(|&ms| ms > 0) {
                    let Some(n) = io.read_timeout(&mut rx, rem) else { break };
                    if let Some(arch) = flydigi::parse_arch(&rx[..n]) {
                        new_arch = arch;
                        break;
                    }
                }
            }

            io.flush();
            let info_cmd = flydigi::build_cmd(flydigi::CMD_INFO, 0x02, entry.out_len);
            if io.write_timeout(&info_cmd, 800) {
                let mut rx = vec![0u8; entry.in_len.max(32)];
                let deadline = Instant::now() + Duration::from_millis(800);
                while let Some(rem) = deadline.checked_duration_since(Instant::now()).map(|d| d.as_millis() as u32).filter(|&ms| ms > 0) {
                    let Some(n) = io.read_timeout(&mut rx, rem) else { break };
                    if let Some((transport, state)) = flydigi::parse_info(&rx[..n], new_arch) {
                        return Some(HidReading {
                            id: format!("flydigi:{:04x}", entry.pid),
                            name: "Flydigi Direwolf 4".into(),
                            kind: DeviceKind::Gamepad,
                            transport,
                            state,
                            physical: entry.path.clone(),
                        });
                    }
                }
            }
        }
        // DInput dongle present but gamepad is off/sleeping -> do not fall back to Xbox 360 pipe.
        if flydigi::DINPUT_PIDS.contains(&(entry.vid, entry.pid)) {
            return Some(HidReading {
                id: format!("flydigi:{:04x}", entry.pid),
                name: "Flydigi Direwolf 4".into(),
                kind: DeviceKind::Gamepad,
                transport: Protocol::Usb24G,
                state: ReadingState::Offline,
                physical: entry.path.clone(),
            });
        }
    }

    // Path B: Flydigi Space Station Named Pipe fallback when XInput 045E:028E is present.
    let has_xinput = entries.iter().any(|e| e.vid == flydigi::XINPUT_VID && e.pid == flydigi::XINPUT_PID);
    if !has_xinput {
        return None;
    }

    let pipe = OverlappedIo::open_pipe(r"\\.\pipe\fcs.sock")?;
    if !pipe.write_timeout(flydigi::STATION_REQ, 1500) {
        return None;
    }

    let deadline = Instant::now() + Duration::from_millis(1500);
    let mut stream = Vec::new();
    let mut chunk = [0u8; 4096];
    while stream.len() < flydigi::MAX_FRAME_LEN {
        let rem = deadline.saturating_duration_since(Instant::now()).as_millis() as u32;
        if rem == 0 {
            break;
        }
        let Some(n) = pipe.read_timeout(&mut chunk, rem) else { break };
        if n == 0 {
            break;
        }
        stream.extend_from_slice(&chunk[..n]);
        while let Some(frame) = flydigi::take_station_frame(&mut stream) {
            if let Some(mut list) = flydigi::parse_station_reply(&frame) {
                if let Some(first) = list.drain(..).next() {
                    return Some(first);
                }
            }
        }
    }
    None
}

fn is_24g_dongle(vid: u16, pid: u16) -> bool {
    (vid == fuhlen::VID && pid == fuhlen::PID) || (vid == leobog::VID && pid == leobog::PID) || flydigi::is_supported_vid_pid(vid, pid)
}

fn detect_wired(entries: &[HidEntry], rules: &[WiredRule], bt_names: &[(String, DeviceKind)]) -> Vec<WiredHit> {
    let mut seen_vp = HashSet::new();
    let mut out = Vec::new();
    let bt_norms: Vec<(String, String, DeviceKind)> = bt_names.iter().map(|(n, k)| (normalize_name(n), n.clone(), *k)).filter(|(norm, ..)| norm.len() >= 4).collect();

    for e in entries {
        if is_24g_dongle(e.vid, e.pid) || !seen_vp.insert((e.vid, e.pid)) {
            continue;
        }
        if let Some(b) = BUILTIN_WIRED_RULES.iter().find(|r| r.vid == e.vid && r.pid == e.pid) {
            out.push(WiredHit { id: Some(b.id.into()), vid: e.vid, pid: e.pid, name: b.name.into(), kind: b.kind });
            continue;
        }
        if let Some(r) = rules.iter().find(|r| r.vid == e.vid && r.pid == e.pid) {
            let name = if r.name.is_empty() { e.product.clone() } else { r.name.clone() };
            out.push(WiredHit { id: None, vid: e.vid, pid: e.pid, name, kind: parse_kind(&r.kind) });
            continue;
        }
        let prod_norm = normalize_name(&e.product);
        if prod_norm.len() >= 4 {
            if let Some((_, bt_name, bt_kind)) = bt_norms.iter().find(|(bn, ..)| *bn == prod_norm) {
                out.push(WiredHit { id: None, vid: e.vid, pid: e.pid, name: bt_name.clone(), kind: *bt_kind });
            }
        }
    }
    out
}

fn poll_once_with(entries: &[HidEntry], rules: &[WiredRule], bt_names: &[(String, DeviceKind)]) -> (Snapshot, bool) {
    let has_fuhlen = entries.iter().any(|e| e.vid == fuhlen::VID && e.pid == fuhlen::PID && e.usage_page == fuhlen::USAGE_PAGE && e.in_len == fuhlen::REPORT_LEN && e.out_len == fuhlen::REPORT_LEN);
    let has_leobog = entries.iter().any(|e| {
        e.vid == leobog::VID && e.pid == leobog::PID && e.usage_page == leobog::USAGE_PAGE && e.usage == leobog::USAGE && e.in_len == leobog::REPORT_LEN && e.out_len == leobog::REPORT_LEN
    });
    let has_flydigi = entries.iter().any(|e| {
        (flydigi::is_supported_vid_pid(e.vid, e.pid) && e.usage_page == flydigi::USAGE_PAGE && e.usage <= flydigi::MAX_USAGE && e.in_len >= flydigi::MIN_IN_LEN && e.out_len >= flydigi::MIN_OUT_LEN)
            || (e.vid == flydigi::XINPUT_VID && e.pid == flydigi::XINPUT_PID)
    });
    let count = has_fuhlen as usize + has_leobog as usize + has_flydigi as usize;
    let (mut fuhlen_res, mut leobog_res, mut flydigi_res) = (None, None, None);
    if count > 1 {
        std::thread::scope(|s| {
            let f = has_fuhlen.then(|| s.spawn(|| poll_fuhlen(entries)));
            let l = has_leobog.then(|| s.spawn(|| poll_leobog(entries)));
            let g = has_flydigi.then(|| s.spawn(|| poll_flydigi(entries)));
            fuhlen_res = f.and_then(|h| h.join().ok().flatten());
            leobog_res = l.and_then(|h| h.join().ok().flatten());
            flydigi_res = g.and_then(|h| h.join().ok().flatten());
        });
    } else {
        if has_fuhlen {
            fuhlen_res = poll_fuhlen(entries);
        }
        if has_leobog {
            leobog_res = poll_leobog(entries);
        }
        if has_flydigi {
            flydigi_res = poll_flydigi(entries);
        }
    }
    let stale = (has_fuhlen && fuhlen_res.is_none()) || (has_leobog && leobog_res.is_none());
    let mut hid = Vec::new();
    hid.extend(fuhlen_res);
    hid.extend(leobog_res);
    hid.extend(flydigi_res);
    let wired = detect_wired(entries, rules, bt_names);
    let any_charging = !wired.is_empty() || hid.iter().any(|h| h.state == ReadingState::Charging);
    let any_sleeping = hid.iter().any(|h| h.state == ReadingState::Sleeping);
    (Snapshot { hid, wired, updated_at: unix_now(), any_charging, any_sleeping }, stale)
}

pub fn start(post: Post<Snapshot>) -> Sender<Cmd> {
    let (tx, rx): (Sender<Cmd>, Receiver<Cmd>) = channel();
    crate::util::thread("wireless", move || {
        let mut rules: Vec<WiredRule> = Vec::new();
        let mut bt_names: Vec<(String, DeviceKind)> = Vec::new();
        let mut cached_entries: Option<Vec<HidEntry>> = None;
        while let Ok(first) = rx.recv() {
            let mut do_poll = false;
            let mut force_enum = false;
            let mut stop = false;
            let mut handle = |c: Cmd| match c {
                Cmd::Poll { force } => {
                    do_poll = true;
                    force_enum |= force;
                }
                Cmd::Config { wired_rules, bt_names: bt } => {
                    rules = wired_rules;
                    bt_names = bt;
                }
                Cmd::Stop => stop = true,
            };
            handle(first);
            while let Ok(next) = rx.try_recv() {
                handle(next);
            }
            if stop {
                break;
            }
            if do_poll {
                if force_enum || cached_entries.is_none() {
                    cached_entries = Some(enumerate_hid());
                }
                let entries = cached_entries.as_deref().unwrap_or(&[]);
                let (mut snap, stale) = poll_once_with(entries, &rules, &bt_names);
                if stale && !force_enum {
                    cached_entries = Some(enumerate_hid());
                    let fresh = cached_entries.as_deref().unwrap_or(&[]);
                    snap = poll_once_with(fresh, &rules, &bt_names).0;
                }
                post(snap);
            }
        }
    });
    tx
}
