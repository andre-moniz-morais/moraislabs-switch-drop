//! Minimal MTP client (PTP over USB) in pure Rust, built on `nusb`.
//!
//! The computer is the "Initiator" and the Switch is the "Responder". Only what
//! is needed to send files is implemented: open a session, list storages and
//! folders, create folders, delete objects and send objects (including files
//! larger than 4 GB).

use nusb::{
    descriptors::TransferType,
    transfer::{Buffer, Bulk, Direction, In, Out},
    DeviceInfo, Endpoint, ErrorKind, Interface, MaybeFuture,
};
use std::{
    fs::File,
    io::Read,
    path::Path,
    process::Command,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    thread,
    time::{Duration, Instant},
};

// ───────────────────────────── PTP/MTP constants ─────────────────────────────

const CT_COMMAND: u16 = 1;
const CT_DATA: u16 = 2;
const CT_RESPONSE: u16 = 3;

const OP_GET_DEVICE_INFO: u16 = 0x1001;
const OP_OPEN_SESSION: u16 = 0x1002;
const OP_CLOSE_SESSION: u16 = 0x1003;
const OP_GET_STORAGE_IDS: u16 = 0x1004;
const OP_GET_STORAGE_INFO: u16 = 0x1005;
const OP_GET_OBJECT_HANDLES: u16 = 0x1007;
const OP_GET_OBJECT_INFO: u16 = 0x1008;
const OP_DELETE_OBJECT: u16 = 0x100B;
const OP_SEND_OBJECT_INFO: u16 = 0x100C;
const OP_SEND_OBJECT: u16 = 0x100D;

const RC_OK: u16 = 0x2001;
const RC_SESSION_ALREADY_OPEN: u16 = 0x201E;

const FMT_UNDEFINED: u16 = 0x3000;
const FMT_ASSOCIATION: u16 = 0x3001; // folder
const ASSOC_GENERIC_FOLDER: u16 = 0x0001;

/// Parent handle that represents the root of a storage.
pub const ROOT: u32 = 0xFFFF_FFFF;

/// Size of each USB write. It must be a multiple of wMaxPacketSize
/// (512 on USB 2, 1024 on USB 3), otherwise the device reads the end of
/// the block as the end of the whole transfer.
const CHUNK: usize = 1024 * 1024;
const READ_CHUNK: usize = 256 * 1024;
const IN_FLIGHT: usize = 4;

const T_SHORT: Duration = Duration::from_secs(30);
const T_LONG: Duration = Duration::from_secs(60 * 15);

// ───────────────────────────── Public types ─────────────────────────────

#[derive(Clone, Debug)]
pub struct StorageInfo {
    pub id: u32,
    pub description: String,
    pub label: String,
    pub max: u64,
    pub free: u64,
}

impl StorageInfo {
    pub fn name(&self) -> String {
        if !self.description.is_empty() {
            self.description.clone()
        } else if !self.label.is_empty() {
            self.label.clone()
        } else {
            format!("Storage {:08X}", self.id)
        }
    }
}

#[derive(Clone, Debug)]
pub struct ObjectInfo {
    pub handle: u32,
    pub name: String,
    pub is_dir: bool,
    pub size: u32,
}

/// A USB device that looks like an MTP device.
pub struct Candidate {
    pub info: DeviceInfo,
    pub label: String,
}

// ───────────────────────────── Discovery ─────────────────────────────

/// Lists USB devices. With `all = false` only devices that look like MTP are returned.
pub fn find_devices(all: bool) -> Result<Vec<Candidate>, String> {
    let list = nusb::list_devices()
        .wait()
        .map_err(|e| format!("Could not list USB devices: {e}"))?;
    let mut out = Vec::new();
    for info in list {
        if info.class() == 9 {
            continue; // hubs
        }
        let product = info.product_string().unwrap_or("").to_string();
        let maker = info.manufacturer_string().unwrap_or("").to_string();
        let looks_mtp = info.vendor_id() == 0x057E // Nintendo
            || product.to_uppercase().contains("MTP")
            || info.interfaces().any(|i| {
                i.class() == 6
                    || (i.class() == 0xFF
                        && i.interface_string().map_or(false, |s| s.to_uppercase().contains("MTP")))
            });
        if all || looks_mtp {
            let name = match (maker.is_empty(), product.is_empty()) {
                (false, false) => format!("{maker} {product}"),
                (true, false) => product,
                (false, true) => maker,
                _ => "USB device".into(),
            };
            out.push(Candidate {
                label: format!(
                    "{name}  [{:04x}:{:04x}]",
                    info.vendor_id(),
                    info.product_id()
                ),
                info,
            });
        }
    }
    Ok(out)
}

/// On macOS, `ptpcamerad` (Image Capture / Photos) grabs every PTP/MTP device
/// as soon as it shows up, and launchd restarts it right after it is killed.
/// So we kill it in a loop (every 100 ms) while we try to claim the interface;
/// once the interface is ours, it can no longer take it.
pub struct PtpGuard {
    stop: Arc<AtomicBool>,
}

const BLOCKERS: [&str; 2] = ["ptpcamerad", "PTPCamera"];

impl PtpGuard {
    pub fn start(admin: bool) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        if cfg!(target_os = "macos") {
            if admin {
                // Run the same loop as root for 60 s (macOS asks for the password).
                let script = format!(
                    "do shell script \"for i in $(seq 1 600); do killall -9 {} 2>/dev/null; sleep 0.1; done\" with administrator privileges",
                    BLOCKERS.join(" ")
                );
                thread::spawn(move || {
                    let _ = Command::new("osascript").args(["-e", &script]).output();
                });
            }
            let s = stop.clone();
            thread::spawn(move || {
                while !s.load(Ordering::Relaxed) {
                    let _ = Command::new("killall").arg("-9").args(BLOCKERS).output();
                    thread::sleep(Duration::from_millis(100));
                }
            });
        }
        Self { stop }
    }
}

impl Drop for PtpGuard {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// Processes that usually block the Switch (shown in the error message).
fn blockers_running() -> String {
    let out = Command::new("pgrep")
        .args([
            "-il",
            "ptpcamera|macdroid|imagecapture|photos|android file transfer|openmtp",
        ])
        .output();
    match out {
        Ok(o) => String::from_utf8_lossy(&o.stdout)
            .lines()
            .map(|l| l.trim().to_string())
            .filter(|l| !l.is_empty())
            .collect::<Vec<_>>()
            .join(", "),
        Err(_) => String::new(),
    }
}

// ───────────────────────────── Serialization ─────────────────────────────

struct Rd<'a> {
    b: &'a [u8],
    p: usize,
}

impl<'a> Rd<'a> {
    fn new(b: &'a [u8]) -> Self {
        Self { b, p: 0 }
    }
    fn take(&mut self, n: usize) -> &'a [u8] {
        let s = self.p.min(self.b.len());
        let e = (self.p + n).min(self.b.len());
        self.p += n;
        &self.b[s..e]
    }
    fn u8(&mut self) -> u8 {
        self.take(1).first().copied().unwrap_or(0)
    }
    fn u16(&mut self) -> u16 {
        let s = self.take(2);
        if s.len() == 2 {
            u16::from_le_bytes([s[0], s[1]])
        } else {
            0
        }
    }
    fn u32(&mut self) -> u32 {
        let s = self.take(4);
        if s.len() == 4 {
            u32::from_le_bytes(s.try_into().unwrap())
        } else {
            0
        }
    }
    fn u64(&mut self) -> u64 {
        let s = self.take(8);
        if s.len() == 8 {
            u64::from_le_bytes(s.try_into().unwrap())
        } else {
            0
        }
    }
    fn string(&mut self) -> String {
        let n = self.u8() as usize;
        let mut units = Vec::with_capacity(n);
        for _ in 0..n {
            units.push(self.u16());
        }
        while units.last() == Some(&0) {
            units.pop();
        }
        String::from_utf16_lossy(&units)
    }
    fn skip_array16(&mut self) {
        let n = self.u32() as usize;
        self.take(n * 2);
    }
    fn array32(&mut self) -> Vec<u32> {
        let n = self.u32() as usize;
        (0..n).map(|_| self.u32()).collect()
    }
}

fn put_u16(v: &mut Vec<u8>, x: u16) {
    v.extend_from_slice(&x.to_le_bytes());
}
fn put_u32(v: &mut Vec<u8>, x: u32) {
    v.extend_from_slice(&x.to_le_bytes());
}
fn put_string(v: &mut Vec<u8>, s: &str) {
    if s.is_empty() {
        v.push(0);
        return;
    }
    let mut units: Vec<u16> = s.encode_utf16().take(254).collect();
    units.push(0);
    v.push(units.len() as u8);
    for u in units {
        put_u16(v, u);
    }
}

fn container(kind: u16, code: u16, tid: u32, params: &[u32]) -> Vec<u8> {
    let mut v = Vec::with_capacity(12 + params.len() * 4);
    put_u32(&mut v, (12 + params.len() * 4) as u32);
    put_u16(&mut v, kind);
    put_u16(&mut v, code);
    put_u32(&mut v, tid);
    for p in params {
        put_u32(&mut v, *p);
    }
    v
}

/// ObjectInfo dataset used by SendObjectInfo.
fn object_info_dataset(storage: u32, parent: u32, name: &str, size: u64, is_dir: bool) -> Vec<u8> {
    let mut v = Vec::new();
    put_u32(&mut v, storage);
    put_u16(
        &mut v,
        if is_dir {
            FMT_ASSOCIATION
        } else {
            FMT_UNDEFINED
        },
    );
    put_u16(&mut v, 0); // protection
                        // > 4 GB: the field is 32-bit; 0xFFFFFFFF means "too large, see the data phase"
    put_u32(
        &mut v,
        if is_dir {
            0
        } else {
            size.min(0xFFFF_FFFF) as u32
        },
    );
    put_u16(&mut v, 0); // thumb format
    for _ in 0..6 {
        put_u32(&mut v, 0); // thumb size/w/h, image w/h/depth
    }
    put_u32(&mut v, parent);
    put_u16(&mut v, if is_dir { ASSOC_GENERIC_FOLDER } else { 0 });
    put_u32(&mut v, 0); // association desc
    put_u32(&mut v, 0); // sequence number
    put_string(&mut v, name);
    put_string(&mut v, ""); // date created
    put_string(&mut v, ""); // date modified
    put_string(&mut v, ""); // keywords
    v
}

fn rc_name(code: u16) -> &'static str {
    match code {
        0x2002 => "general error",
        0x2005 => "operation not supported",
        0x2008 => "invalid storage",
        0x2009 => "invalid object",
        0x200C => "storage full",
        0x200D => "object write-protected",
        0x200E => "storage is read-only",
        0x200F => "access denied",
        0x2019 => "device busy",
        0x201A => "invalid destination folder",
        0x201D => "invalid parameter",
        0xA809 => "object too large",
        _ => "unknown error",
    }
}

struct Response {
    code: u16,
    params: Vec<u32>,
}

// ───────────────────────────── Session ─────────────────────────────

pub struct Mtp {
    _iface: Interface,
    ep_in: Endpoint<Bulk, In>,
    ep_out: Endpoint<Bulk, Out>,
    mps_out: usize,
    tid: u32,
    rx: Vec<u8>,
    pub model: String,
}

impl Mtp {
    /// Opens the device, claims the MTP interface and opens a session.
    /// With `admin = true` the loop that kills ptpcamerad runs as root.
    pub fn open(info: &DeviceInfo, admin: bool) -> Result<Self, String> {
        let guard = PtpGuard::start(admin);
        let r = Self::try_open(info, if admin { 60 } else { 10 });
        drop(guard);
        r
    }

    fn try_open(info: &DeviceInfo, secs: u64) -> Result<Self, String> {
        let device = info
            .open()
            .wait()
            .map_err(|e| format!("Could not open the device: {e}"))?;
        let config = device
            .active_configuration()
            .map_err(|e| format!("No active USB configuration: {e}"))?;

        // Pick the interface with a bulk IN/OUT endpoint pair,
        // preferring class 6 (Still Image/PTP), then 0xFF (vendor/MTP).
        let mut best_score = 0u8;
        let mut chosen = None; // (interface, alt, ep_in, ep_out, mps_out)
        for alt in config.interface_alt_settings() {
            let mut ep_in = None;
            let mut ep_out = None;
            for ep in alt.endpoints() {
                if ep.transfer_type() != TransferType::Bulk {
                    continue;
                }
                match ep.direction() {
                    Direction::In => ep_in = ep_in.or(Some(ep.address())),
                    Direction::Out => {
                        if ep_out.is_none() {
                            ep_out = Some((ep.address(), ep.max_packet_size()));
                        }
                    }
                }
            }
            if let (Some(i), Some((o, mps))) = (ep_in, ep_out) {
                let score = match alt.class() {
                    6 => 3,
                    0xFF => 2,
                    _ => 1,
                };
                if score > best_score {
                    best_score = score;
                    chosen = Some((alt.interface_number(), alt.alternate_setting(), i, o, mps));
                }
            }
        }
        let (intf, alt, ep_in_addr, ep_out_addr, mps_out) =
            chosen.ok_or("This device has no MTP interface (bulk endpoints).")?;
        drop(config);

        let deadline = Instant::now() + Duration::from_secs(secs);
        let iface = loop {
            match device.claim_interface(intf).wait() {
                Ok(i) => break i,
                Err(e) if e.kind() == ErrorKind::Busy && Instant::now() < deadline => {
                    thread::sleep(Duration::from_millis(50));
                }
                Err(e) => {
                    let who = blockers_running();
                    let who = if who.is_empty() {
                        String::new()
                    } else {
                        format!(" Suspicious processes: {who}.")
                    };
                    return Err(format!(
                        "Another program is using the Switch ({e}).{who} Quit MacDroid/OpenMTP and try \"Connect as admin\"."
                    ));
                }
            }
        };
        if alt != 0 {
            iface
                .set_alt_setting(alt)
                .wait()
                .map_err(|e| format!("set_alt_setting failed: {e}"))?;
        }
        let ep_in = iface
            .endpoint::<Bulk, In>(ep_in_addr)
            .map_err(|e| e.to_string())?;
        let ep_out = iface
            .endpoint::<Bulk, Out>(ep_out_addr)
            .map_err(|e| e.to_string())?;

        let mut m = Mtp {
            _iface: iface,
            ep_in,
            ep_out,
            mps_out: mps_out.max(1),
            tid: 0,
            rx: Vec::new(),
            model: String::new(),
        };

        m.model = m.device_model().unwrap_or_default();

        let r = m.transaction(OP_OPEN_SESSION, &[1], None, T_SHORT)?.1;
        if r.code != RC_OK && r.code != RC_SESSION_ALREADY_OPEN {
            return Err(format!(
                "OpenSession failed: 0x{:04X} ({})",
                r.code,
                rc_name(r.code)
            ));
        }
        Ok(m)
    }

    pub fn close(&mut self) {
        let _ = self.transaction(OP_CLOSE_SESSION, &[], None, Duration::from_secs(3));
    }

    // ── Transport ──

    fn next_tid(&mut self) -> u32 {
        self.tid = self.tid.wrapping_add(1);
        if self.tid == 0 || self.tid == 0xFFFF_FFFF {
            self.tid = 1;
        }
        self.tid
    }

    fn write(&mut self, data: Vec<u8>, timeout: Duration) -> Result<(), String> {
        let c = self.ep_out.transfer_blocking(Buffer::from(data), timeout);
        c.status.map_err(|e| format!("USB error (write): {e:?}"))
    }

    /// Sends a complete phase: if its length is a multiple of the packet size,
    /// a zero-length packet (ZLP) follows so the device knows it has ended.
    fn write_phase(&mut self, data: Vec<u8>, timeout: Duration) -> Result<(), String> {
        let zlp = !data.is_empty() && data.len() % self.mps_out == 0;
        self.write(data, timeout)?;
        if zlp {
            self.write(Vec::new(), timeout)?;
        }
        Ok(())
    }

    /// Reads one complete container (type, code, transaction id, payload).
    fn read_container(&mut self, timeout: Duration) -> Result<(u16, u16, u32, Vec<u8>), String> {
        loop {
            if self.rx.len() >= 12 {
                let len = u32::from_le_bytes(self.rx[0..4].try_into().unwrap()) as usize;
                let len = len.max(12);
                if self.rx.len() >= len {
                    let kind = u16::from_le_bytes([self.rx[4], self.rx[5]]);
                    let code = u16::from_le_bytes([self.rx[6], self.rx[7]]);
                    let tid = u32::from_le_bytes(self.rx[8..12].try_into().unwrap());
                    let payload = self.rx[12..len].to_vec();
                    self.rx.drain(..len);
                    return Ok((kind, code, tid, payload));
                }
            }
            let c = self
                .ep_in
                .transfer_blocking(Buffer::new(READ_CHUNK), timeout);
            if let Err(e) = c.status {
                return Err(format!("USB error (read): {e:?}"));
            }
            let n = c.actual_len.min(c.buffer.len());
            self.rx.extend_from_slice(&c.buffer[..n]);
        }
    }

    fn read_response(&mut self, timeout: Duration) -> Result<(Vec<u8>, Response), String> {
        let mut data = Vec::new();
        loop {
            let (kind, code, tid, payload) = self.read_container(timeout)?;
            if tid != self.tid {
                continue; // leftover from an earlier session (e.g. ptpcamerad)
            }
            match kind {
                CT_DATA => data = payload,
                CT_RESPONSE => {
                    let mut r = Rd::new(&payload);
                    let params = (0..payload.len() / 4).map(|_| r.u32()).collect();
                    return Ok((data, Response { code, params }));
                }
                _ => {} // events or garbage: ignore
            }
        }
    }

    fn transaction(
        &mut self,
        op: u16,
        params: &[u32],
        data_out: Option<&[u8]>,
        timeout: Duration,
    ) -> Result<(Vec<u8>, Response), String> {
        let tid = self.next_tid();
        self.write(container(CT_COMMAND, op, tid, params), timeout)?;
        if let Some(d) = data_out {
            let mut c = Vec::with_capacity(12 + d.len());
            put_u32(&mut c, (12 + d.len()) as u32);
            put_u16(&mut c, CT_DATA);
            put_u16(&mut c, op);
            put_u32(&mut c, tid);
            c.extend_from_slice(d);
            self.write_phase(c, timeout)?;
        }
        self.read_response(timeout)
    }

    fn ok(r: &Response, what: &str) -> Result<(), String> {
        if r.code == RC_OK {
            Ok(())
        } else {
            Err(format!("{what}: 0x{:04X} ({})", r.code, rc_name(r.code)))
        }
    }

    // ── Operations ──

    fn device_model(&mut self) -> Result<String, String> {
        let (d, r) = self.transaction(OP_GET_DEVICE_INFO, &[], None, T_SHORT)?;
        Self::ok(&r, "GetDeviceInfo")?;
        let mut rd = Rd::new(&d);
        rd.u16(); // standard version
        rd.u32(); // vendor ext id
        rd.u16(); // vendor ext version
        rd.string(); // vendor ext desc
        rd.u16(); // functional mode
        for _ in 0..5 {
            rd.skip_array16(); // ops, events, props, capture, playback
        }
        let maker = rd.string();
        let model = rd.string();
        Ok(format!("{maker} {model}").trim().to_string())
    }

    pub fn storages(&mut self) -> Result<Vec<StorageInfo>, String> {
        let (d, r) = self.transaction(OP_GET_STORAGE_IDS, &[], None, T_SHORT)?;
        Self::ok(&r, "GetStorageIDs")?;
        let ids = Rd::new(&d).array32();
        let mut out = Vec::new();
        for id in ids {
            let (d, r) = self.transaction(OP_GET_STORAGE_INFO, &[id], None, T_SHORT)?;
            if r.code != RC_OK {
                continue;
            }
            let mut rd = Rd::new(&d);
            rd.u16(); // storage type
            rd.u16(); // fs type
            rd.u16(); // access
            let max = rd.u64();
            let free = rd.u64();
            rd.u32(); // free images
            let description = rd.string();
            let label = rd.string();
            out.push(StorageInfo {
                id,
                description,
                label,
                max,
                free,
            });
        }
        Ok(out)
    }

    pub fn list(&mut self, storage: u32, parent: u32) -> Result<Vec<ObjectInfo>, String> {
        let (d, r) =
            self.transaction(OP_GET_OBJECT_HANDLES, &[storage, 0, parent], None, T_SHORT)?;
        Self::ok(&r, "GetObjectHandles")?;
        let handles = Rd::new(&d).array32();
        let mut out = Vec::with_capacity(handles.len());
        for h in handles {
            let (d, r) = self.transaction(OP_GET_OBJECT_INFO, &[h], None, T_SHORT)?;
            if r.code != RC_OK {
                continue;
            }
            let mut rd = Rd::new(&d);
            rd.u32(); // storage
            let format = rd.u16();
            rd.u16(); // protection
            let size = rd.u32();
            rd.take(2 + 4 * 6); // thumb format + 6 x u32
            rd.u32(); // parent
            let assoc = rd.u16();
            rd.u32(); // assoc desc
            rd.u32(); // seq
            let name = rd.string();
            out.push(ObjectInfo {
                handle: h,
                name,
                is_dir: format == FMT_ASSOCIATION || assoc == ASSOC_GENERIC_FOLDER,
                size,
            });
        }
        out.sort_by(|a, b| {
            b.is_dir
                .cmp(&a.is_dir)
                .then(a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        });
        Ok(out)
    }

    pub fn delete(&mut self, handle: u32) -> Result<(), String> {
        let r = self
            .transaction(OP_DELETE_OBJECT, &[handle, 0], None, T_SHORT)?
            .1;
        Self::ok(&r, "DeleteObject")
    }

    /// Creates a folder and returns its handle.
    pub fn mkdir(&mut self, storage: u32, parent: u32, name: &str) -> Result<u32, String> {
        let ds = object_info_dataset(storage, parent, name, 0, true);
        let r = self
            .transaction(OP_SEND_OBJECT_INFO, &[storage, parent], Some(&ds), T_SHORT)?
            .1;
        Self::ok(&r, "Create folder")?;
        r.params
            .get(2)
            .copied()
            .ok_or_else(|| "Create folder: response has no handle".into())
    }

    /// Sends a file. `progress` receives the number of bytes sent so far.
    pub fn upload(
        &mut self,
        storage: u32,
        parent: u32,
        local: &Path,
        progress: &mut dyn FnMut(u64),
    ) -> Result<(), String> {
        let mut file = File::open(local).map_err(|e| format!("Could not open the file: {e}"))?;
        let size = file.metadata().map_err(|e| e.to_string())?.len();
        let name = local
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .ok_or("Invalid file name")?;

        // 1) SendObjectInfo: announce name, size and destination
        let ds = object_info_dataset(storage, parent, &name, size, false);
        let r = self
            .transaction(OP_SEND_OBJECT_INFO, &[storage, parent], Some(&ds), T_SHORT)?
            .1;
        Self::ok(&r, "SendObjectInfo")?;

        // 2) SendObject: command + streamed data phase
        let tid = self.next_tid();
        self.write(container(CT_COMMAND, OP_SEND_OBJECT, tid, &[]), T_SHORT)?;

        let total = 12 + size;
        let mut header = Vec::with_capacity(12);
        put_u32(
            &mut header,
            if total > 0xFFFF_FFFF {
                0xFFFF_FFFF
            } else {
                total as u32
            },
        );
        put_u16(&mut header, CT_DATA);
        put_u16(&mut header, OP_SEND_OBJECT);
        put_u32(&mut header, tid);

        let mut read_total = 0u64;
        let mut acked = 0u64; // bytes (incl. header) acknowledged by USB
        let mut first = true;
        loop {
            let mut buf = Vec::with_capacity(CHUNK);
            if first {
                buf.extend_from_slice(&header);
                first = false;
            }
            let want = ((CHUNK - buf.len()) as u64).min(size - read_total) as usize;
            let start = buf.len();
            buf.resize(start + want, 0);
            file.read_exact(&mut buf[start..])
                .map_err(|e| format!("Error reading the file: {e}"))?;
            read_total += want as u64;
            self.ep_out.submit(Buffer::from(buf));

            while self.ep_out.pending() >= IN_FLIGHT {
                acked += self.wait_out()?;
                progress(acked.saturating_sub(12));
            }
            if read_total >= size {
                break;
            }
        }
        while self.ep_out.pending() > 0 {
            acked += self.wait_out()?;
            progress(acked.saturating_sub(12));
        }
        if total % self.mps_out as u64 == 0 {
            self.write(Vec::new(), T_SHORT)?; // ZLP
        }

        // 3) Response (may take a while: the Switch may be installing)
        let (_, r) = self.read_response(T_LONG)?;
        Self::ok(&r, "SendObject")?;
        progress(size);
        Ok(())
    }

    fn wait_out(&mut self) -> Result<u64, String> {
        match self.ep_out.wait_next_complete(Duration::from_secs(120)) {
            Some(c) => {
                c.status
                    .map_err(|e| format!("USB error while sending: {e:?}"))?;
                Ok(c.actual_len as u64)
            }
            None => {
                self.ep_out.cancel_all();
                Err("The Switch stopped responding (timeout).".into())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn string_roundtrip() {
        for s in [
            "",
            "game.nsp",
            "Some Game – Deluxe [0100F2C0115B6000].nsz",
            "Café ñ",
        ] {
            let mut v = Vec::new();
            put_string(&mut v, s);
            assert_eq!(Rd::new(&v).string(), s);
        }
    }

    #[test]
    fn object_info_layout() {
        let ds = object_info_dataset(0x10001, 0x42, "game.xci", 5_000_000_000, false);
        // Same parsing that `list()` does for GetObjectInfo
        let mut rd = Rd::new(&ds);
        assert_eq!(rd.u32(), 0x10001);
        assert_eq!(rd.u16(), FMT_UNDEFINED);
        rd.u16();
        assert_eq!(rd.u32(), 0xFFFF_FFFF); // > 4 GB
        rd.take(2 + 4 * 6);
        assert_eq!(rd.u32(), 0x42);
        assert_eq!(rd.u16(), 0);
        rd.u32();
        rd.u32();
        assert_eq!(rd.string(), "game.xci");

        let dir = object_info_dataset(1, ROOT, "Folder", 0, true);
        let mut rd = Rd::new(&dir);
        rd.u32();
        assert_eq!(rd.u16(), FMT_ASSOCIATION);
        rd.take(2 + 4 + 2 + 4 * 6 + 4);
        assert_eq!(rd.u16(), ASSOC_GENERIC_FOLDER);
    }

    #[test]
    fn command_container() {
        let c = container(CT_COMMAND, OP_SEND_OBJECT_INFO, 7, &[1, ROOT]);
        assert_eq!(c.len(), 20);
        assert_eq!(&c[0..4], &20u32.to_le_bytes());
        assert_eq!(&c[4..6], &1u16.to_le_bytes());
        assert_eq!(&c[6..8], &0x100Cu16.to_le_bytes());
        assert_eq!(&c[8..12], &7u32.to_le_bytes());
    }
}
