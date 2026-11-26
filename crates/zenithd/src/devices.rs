//! Paired devices for Phone and browser reach (ADR-010): six-digit pairing
//! codes, the devices file, address discovery and the plain /pair page.
//!
//! A device keeps a random 256-bit credential in an HttpOnly cookie; zenithd
//! keeps only its SHA-256 in `records/devices.json` under its home, so a
//! copy of that file cannot be turned back into a working cookie.

use crate::json::{self, Value};
use crate::util::{html, now_ms, random_u64, same_secret};
use std::fs::{self, File};
#[cfg(unix)]
use std::io::Read;
use std::io::{self, Write};
use std::net::{IpAddr, Ipv4Addr, UdpSocket};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// How long a pairing code works.
pub const CODE_LIFE: Duration = Duration::from_secs(300);
/// Wrong codes allowed within [`FAIL_WINDOW`] before pairing waits.
pub const MAX_FAILS: usize = 5;
/// The window wrong codes are counted in.
pub const FAIL_WINDOW: Duration = Duration::from_secs(60);
/// The longest device name kept, in characters.
pub const NAME_MAX: usize = 48;
/// The cookie a paired device sends.
pub const COOKIE: &str = "Zenith-Device";
/// How long the cookie lasts: 180 days.
pub const COOKIE_MAX_AGE: u64 = 15_552_000;

/// Why a pairing attempt failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PairError {
    /// The code does not match the one in use (or none is in use).
    Invalid,
    /// The code matched, but its five minutes are over.
    Expired,
    /// Too many wrong codes in the last minute.
    RateLimited,
    /// No device name was given.
    NoName,
    /// The devices file could not be written, or could not be read at
    /// start and so is never written over.
    Unsaved,
    /// The system's random source could not be read.
    NoRandom,
    /// Zenith is locked on the main machine (signin.rs): nothing pairs.
    Locked,
}

impl PairError {
    /// The plain message the /pair page shows.
    pub fn message(self) -> &'static str {
        match self {
            PairError::Invalid => {
                "That code does not match. Check the six digits on your main machine and try again."
            }
            PairError::Expired => {
                "That code has expired. Generate a new code in Devices and reach."
            }
            PairError::RateLimited => "Too many attempts. Wait a minute before trying again.",
            PairError::NoName => "Give this device a name so you can recognise it later.",
            PairError::Unsaved => "Zenith could not save this device. Try again in a moment.",
            PairError::NoRandom => {
                "Zenith could not make a safe credential on your main machine, so it did not pair. Restart Zenith there and try again."
            }
            PairError::Locked => {
                "Zenith is locked on the main machine. Unlock it there, then pair this device."
            }
        }
    }

    /// The HTTP status for this error.
    pub fn status(self) -> u16 {
        match self {
            PairError::RateLimited => 429,
            PairError::Locked => 423,
            PairError::Unsaved | PairError::NoRandom => 500,
            _ => 400,
        }
    }
}

/// One paired device. The raw credential is never kept.
#[derive(Clone, Debug, PartialEq)]
pub struct Device {
    /// A random id, for revoking.
    pub id: String,
    /// The name its owner gave it.
    pub name: String,
    /// SHA-256 of its credential, as hex.
    pub token_sha256: String,
    /// When it was paired, in milliseconds since the epoch.
    pub paired_at: u64,
    /// When it was last seen, in milliseconds since the epoch.
    pub last_seen: u64,
}

impl Device {
    /// The device as the faces get it (no hash).
    pub fn to_json(&self) -> Value {
        json::obj([
            ("id", Value::from(self.id.as_str())),
            ("name", Value::from(self.name.as_str())),
            ("pairedAt", Value::from(self.paired_at)),
            ("lastSeen", Value::from(self.last_seen)),
        ])
    }

    fn to_record(&self) -> Value {
        json::obj([
            ("id", Value::from(self.id.as_str())),
            ("name", Value::from(self.name.as_str())),
            ("token_sha256", Value::from(self.token_sha256.as_str())),
            ("paired_at", Value::from(self.paired_at)),
            ("last_seen", Value::from(self.last_seen)),
        ])
    }

    fn from_record(v: &Value) -> Option<Device> {
        let hash = v.str_of("token_sha256")?;
        if hash.len() != 64 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let num = |k: &str| v.get(k).and_then(Value::as_f64).map_or(0, |n| n as u64);
        Some(Device {
            id: v.str_of("id")?.to_string(),
            name: v.str_of("name").unwrap_or("Device").to_string(),
            token_sha256: hash.to_ascii_lowercase(),
            paired_at: num("paired_at"),
            last_seen: num("last_seen"),
        })
    }
}

struct Pairing {
    code: String,
    until: Instant,
}

/// The paired devices, the pairing code in use and recent wrong codes.
pub struct DeviceStore {
    path: PathBuf,
    devices: Vec<Device>,
    pairing: Option<Pairing>,
    fails: Vec<Instant>,
    /// Why the file may not be written: it was there but could not be read
    /// (or set aside), so writing would lose the devices in it.
    locked: Option<String>,
}

impl DeviceStore {
    /// Loads `records/devices.json` under `home`. A missing file is no
    /// devices; a damaged one is set aside (never deleted) and named in the
    /// returned notice. One that cannot be read (or set aside) is never
    /// written over: pairing and removing devices wait until a restart.
    pub fn load(home: &Path) -> (DeviceStore, Option<String>) {
        let path = home.join("records").join("devices.json");
        let mut store = DeviceStore {
            path: path.clone(),
            devices: Vec::new(),
            pairing: None,
            fails: Vec::new(),
            locked: None,
        };
        let text = match fs::read_to_string(&path) {
            Ok(t) => t,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return (store, None),
            Err(e) => {
                let note = format!(
                    "Could not read {}: {e}. Pairing is paused so the file is not written over.",
                    path.display()
                );
                store.locked = Some(note.clone());
                return (store, Some(note));
            }
        };
        let list = json::parse(&text).ok().and_then(|d| {
            d.get("devices")
                .and_then(Value::as_array)
                .map(<[Value]>::to_vec)
        });
        match list {
            Some(list) => {
                store.devices = list.iter().filter_map(Device::from_record).collect();
                (store, None)
            }
            None => {
                let aside = path.with_file_name(format!("devices.json.damaged-{}", now_ms()));
                let moved = fs::rename(&path, &aside).is_ok();
                let note = if moved {
                    format!(
                        "{} was damaged and is kept as {}; no devices are paired.",
                        path.display(),
                        aside.display()
                    )
                } else {
                    let note = format!(
                        "{} is damaged and could not be set aside. Pairing is paused so it is not written over.",
                        path.display()
                    );
                    store.locked = Some(note.clone());
                    note
                };
                (store, Some(note))
            }
        }
    }

    /// The paired devices, oldest first.
    pub fn devices(&self) -> &[Device] {
        &self.devices
    }

    fn save(&self) -> io::Result<()> {
        if let Some(why) = &self.locked {
            return Err(io::Error::other(why.clone()));
        }
        let doc = json::obj([(
            "devices",
            Value::Arr(self.devices.iter().map(Device::to_record).collect()),
        )]);
        write_private(&self.path, doc.to_pretty().as_bytes())
    }

    /// Makes a fresh code (the old one stops working) and clears the count
    /// of wrong codes: the owner asked for it on the main machine. Fails
    /// when the system's random source cannot be read.
    pub fn new_code(&mut self) -> io::Result<String> {
        let code = six_digits()?;
        self.pairing = Some(Pairing {
            code: code.clone(),
            until: Instant::now() + CODE_LIFE,
        });
        self.fails.clear();
        Ok(code)
    }

    /// The code in use and its seconds left, if one has not expired.
    pub fn pairing(&self) -> Option<(String, u64)> {
        let p = self.pairing.as_ref()?;
        let left = p.until.checked_duration_since(Instant::now())?;
        if left.is_zero() {
            return None;
        }
        Some((p.code.clone(), left.as_secs()))
    }

    /// Pairs a device named `name` with `code`. On success the code is used
    /// up and the new credential (64 hex digits) is returned, once.
    pub fn pair(&mut self, code: &str, name: &str) -> Result<(String, Device), PairError> {
        let now = Instant::now();
        let name = self.admit(code, name, now)?;
        if self.locked.is_some() {
            return Err(PairError::Unsaved);
        }
        let token = hex(&random_bytes::<32>().map_err(|_| PairError::NoRandom)?);
        let id = hex(&random_bytes::<8>().map_err(|_| PairError::NoRandom)?);
        let at = now_ms();
        let device = Device {
            id,
            name,
            token_sha256: sha256_hex(token.as_bytes()),
            paired_at: at,
            last_seen: at,
        };
        self.devices.push(device.clone());
        if self.save().is_err() {
            self.devices.pop();
            return Err(PairError::Unsaved);
        }
        self.pairing = None;
        Ok((token, device))
    }

    /// A pairing try while Zenith is locked: every check `pair` makes (a
    /// wrong code counts toward the limit), yet nothing pairs and the code
    /// is not used up. The right code hears `Locked`; anything else the
    /// error it would have had.
    pub fn try_code(&mut self, code: &str, name: &str) -> PairError {
        match self.admit(code, name, Instant::now()) {
            Ok(_) => PairError::Locked,
            Err(e) => e,
        }
    }

    /// The checks every pairing try passes first: the limit on wrong codes,
    /// a name, the code, its five minutes. Returns the cleaned name.
    fn admit(&mut self, code: &str, name: &str, now: Instant) -> Result<String, PairError> {
        self.fails.retain(|t| now.duration_since(*t) < FAIL_WINDOW);
        if self.fails.len() >= MAX_FAILS {
            return Err(PairError::RateLimited);
        }
        let name = clean_name(name);
        if name.is_empty() {
            return Err(PairError::NoName);
        }
        let given: String = code
            .chars()
            .filter(|c| !c.is_whitespace() && *c != '-')
            .collect();
        let matches = self
            .pairing
            .as_ref()
            .is_some_and(|p| given.len() == 6 && same_secret(&given, &p.code));
        if !matches {
            self.fails.push(now);
            return Err(PairError::Invalid);
        }
        if self.pairing.as_ref().is_some_and(|p| now >= p.until) {
            self.pairing = None;
            return Err(PairError::Expired);
        }
        Ok(name)
    }

    /// The id of the device this credential belongs to. Marks it seen; the
    /// file is written at most once a minute per device for that.
    pub fn verify(&mut self, token: &str) -> Option<String> {
        if token.len() != 64 || !token.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let hash = sha256_hex(token.as_bytes());
        let now = now_ms();
        let device = self
            .devices
            .iter_mut()
            .find(|d| same_secret(&d.token_sha256, &hash))?;
        let id = device.id.clone();
        if now.saturating_sub(device.last_seen) >= 60_000 {
            device.last_seen = now;
            let _ = self.save();
        }
        Some(id)
    }

    /// Removes a device; its cookie stops working at once. `Ok(false)` when
    /// no device has that id.
    pub fn revoke(&mut self, id: &str) -> io::Result<bool> {
        let Some(i) = self.devices.iter().position(|d| d.id == id) else {
            return Ok(false);
        };
        let gone = self.devices.remove(i);
        if let Err(e) = self.save() {
            self.devices.insert(i, gone);
            return Err(e);
        }
        Ok(true)
    }
}

/// A device name kept to one line of at most [`NAME_MAX`] characters.
fn clean_name(name: &str) -> String {
    let one_line: String = name
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let words: Vec<&str> = one_line.split_whitespace().collect();
    words.join(" ").chars().take(NAME_MAX).collect()
}

/// Writes a file only its owner can read, atomically: a temp file beside it
/// (mode 0600 on Unix), flushed, then renamed over it.
pub(crate) fn write_private(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let dir = path.parent().unwrap_or(Path::new("."));
    fs::create_dir_all(dir)?;
    let tmp = path.with_extension(format!("json.{:x}.tmp", random_u64()));
    let result = (|| {
        let mut opts = fs::OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let mut f = opts.open(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        fs::rename(&tmp, path)?;
        if let Ok(d) = File::open(dir) {
            let _ = d.sync_all();
        }
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

/// `N` random bytes from the system's cryptographic random source (`/dev/urandom`
/// on Unix; fresh OS-seeded `BCryptGenRandom` thread keys whitened with SHA-256 on
/// Windows, keeping `unsafe_code = "forbid"` and zero external crates).
/// There is no weaker fallback: without it, pairing is refused.
#[cfg(unix)]
pub fn random_bytes<const N: usize>() -> io::Result<[u8; N]> {
    let mut out = [0u8; N];
    File::open("/dev/urandom").and_then(|mut f| f.read_exact(&mut out))?;
    Ok(out)
}

/// `N` random bytes from Windows' cryptographic random source (`BCryptGenRandom`
/// seeds each new thread's `RandomState`). Four fresh OS seeds (512 bits) are
/// whitened per block with SHA-256; if a thread cannot spawn, `Err` refuses pairing.
#[cfg(not(unix))]
pub fn random_bytes<const N: usize>() -> io::Result<[u8; N]> {
    use std::collections::hash_map::RandomState;
    use std::hash::{BuildHasher, Hasher};
    let mut out = [0u8; N];
    let mut filled = 0;
    let mut block: u64 = 0;
    while filled < N {
        let mut pool = Vec::with_capacity(80);
        pool.extend_from_slice(&block.to_le_bytes());
        pool.extend_from_slice(&std::process::id().to_le_bytes());
        pool.extend_from_slice(&now_ms().to_le_bytes());
        for round in 0u64..4 {
            let pair = std::thread::Builder::new()
                .spawn(move || {
                    let s = RandomState::new();
                    let mut h1 = s.build_hasher();
                    h1.write_u64(round);
                    let mut h2 = s.build_hasher();
                    h2.write_u64(round ^ 0x9e37_79b9_7f4a_7c15);
                    (h1.finish(), h2.finish())
                })?
                .join()
                .map_err(|_| io::Error::other("random seed thread failed"))?;
            pool.extend_from_slice(&pair.0.to_le_bytes());
            pool.extend_from_slice(&pair.1.to_le_bytes());
        }
        let digest = crate::crypto::sha256(&pool);
        let take = (N - filled).min(digest.len());
        out[filled..filled + take].copy_from_slice(&digest[..take]);
        filled += take;
        block += 1;
    }
    Ok(out)
}

/// Six digits, 000000 to 999999, each equally likely: draws at or above the
/// largest multiple of a million below 2^32 are drawn again.
pub fn six_digits() -> io::Result<String> {
    const LIMIT: u32 = 4_294_000_000;
    loop {
        let n = u32::from_le_bytes(random_bytes::<4>()?);
        if n < LIMIT {
            return Ok(format!("{:06}", n % 1_000_000));
        }
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// SHA-256 of `data` as 64 lower-case hex digits (FIPS 180-4).
pub fn sha256_hex(data: &[u8]) -> String {
    hex(&crate::crypto::sha256(data))
}

/// Whether a phone could reach this address over a home network or
/// Tailscale: 10/8, 172.16/12, 192.168/16 or 100.64/10.
pub fn is_reachable_private(ip: Ipv4Addr) -> bool {
    let [a, b, ..] = ip.octets();
    ip.is_private() || (a == 100 && (64..=127).contains(&b))
}

/// Whether a connection to the reach port may be served: from loopback,
/// a home network or Tailscale. Anything else is closed unanswered.
pub fn is_allowed_peer(ip: IpAddr) -> bool {
    let v4 = match ip {
        IpAddr::V4(v4) => Some(v4),
        IpAddr::V6(v6) if v6.is_loopback() => return true,
        IpAddr::V6(v6) => v6.to_ipv4_mapped(),
    };
    v4.is_some_and(|v4| v4.is_loopback() || is_reachable_private(v4))
}

/// The order addresses are offered in: home network, then Tailscale.
fn rank(ip: Ipv4Addr) -> u8 {
    u8::from(!ip.is_private())
}

/// The addresses worth offering, best first: the one the system sends from
/// by default (`route`, most likely the Wi-Fi or wired network a phone is
/// on, rather than a Docker or virtual-machine bridge), then the home
/// network, then Tailscale. Public, loopback and link-local addresses are
/// left out, so they are never offered nor accepted as a Host.
pub fn order_ips(mut found: Vec<Ipv4Addr>, route: Option<Ipv4Addr>) -> Vec<Ipv4Addr> {
    found.retain(|ip| is_reachable_private(*ip));
    found.sort_by_key(|ip| (rank(*ip), ip.octets()));
    found.dedup();
    if let Some(r) = route.filter(|r| is_reachable_private(*r)) {
        found.retain(|ip| *ip != r);
        found.insert(0, r);
    }
    found
}

/// The address the system would send from towards `probe` (a UDP connect
/// sends no packets).
fn source_towards(probe: &str) -> Option<Ipv4Addr> {
    let local = UdpSocket::bind("0.0.0.0:0")
        .and_then(|s| s.connect(probe).map(|_| s))
        .and_then(|s| s.local_addr())
        .ok()?;
    match local.ip() {
        IpAddr::V4(ip) => Some(ip),
        IpAddr::V6(_) => None,
    }
}

/// This machine's IPv4 addresses another device could use, in
/// Extracts interface IPv4 addresses from `ipconfig` output, ignoring Subnet Mask and
/// Default Gateway rows and stripping trailing `(Preferred)`-style markers.
#[cfg(any(windows, test))]
fn parse_ipconfig_ipv4(text: &str) -> Vec<Ipv4Addr> {
    let mut out = Vec::new();
    for line in text.lines() {
        let Some((lhs, rhs)) = line.split_once(':') else {
            continue;
        };
        let label = lhs.to_ascii_lowercase();
        if !(label.contains("ipv4") || label.contains("ip address")) {
            continue;
        }
        let rhs = rhs.trim();
        let candidate = match rhs.find('(') {
            Some(i) => rhs[..i].trim(),
            None => rhs,
        };
        if let Ok(ip) = candidate.parse::<Ipv4Addr>() {
            out.push(ip);
        }
    }
    out
}

/// Every reachable IPv4 address this machine holds, best first, in
/// [`order_ips`] order: from `ip -4 -o addr show` (Unix) or `ipconfig`
/// (Windows) when there, the default-route address and Tailscale's.
pub fn discover_ips() -> Vec<Ipv4Addr> {
    let mut found: Vec<Ipv4Addr> = Vec::new();
    #[cfg(unix)]
    if let Ok(out) = std::process::Command::new("ip")
        .args(["-4", "-o", "addr", "show"])
        .stderr(std::process::Stdio::null())
        .output()
    {
        let text = String::from_utf8_lossy(&out.stdout);
        for line in text.lines() {
            let mut words = line.split_whitespace();
            while let Some(w) = words.next() {
                if w == "inet" {
                    if let Some(ip) = words
                        .next()
                        .and_then(|a| a.split('/').next())
                        .and_then(|a| a.parse().ok())
                    {
                        found.push(ip);
                    }
                    break;
                }
            }
        }
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let root = std::env::var_os("SystemRoot")
            .filter(|s| !s.is_empty())
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| std::path::PathBuf::from(r"C:\Windows"));
        if let Ok(out) = std::process::Command::new(root.join(r"System32\ipconfig.exe"))
            .creation_flags(0x0800_0000)
            .stderr(std::process::Stdio::null())
            .output()
        {
            found.extend(parse_ipconfig_ipv4(&String::from_utf8_lossy(&out.stdout)));
        }
    }
    found.extend(source_towards("100.100.100.100:80"));
    order_ips(found, source_towards("192.0.2.1:80"))
}

/// The addresses to open on another device for this reach port, best
/// first; 127.0.0.1 when no other address is found.
pub fn discover_urls(reach_port: u16) -> Vec<String> {
    urls_for(&discover_ips(), reach_port)
}

/// The addresses for these IPs and port (127.0.0.1 when there are none).
pub fn urls_for(ips: &[Ipv4Addr], reach_port: u16) -> Vec<String> {
    if ips.is_empty() {
        return vec![format!("http://127.0.0.1:{reach_port}/")];
    }
    ips.iter()
        .map(|ip| format!("http://{ip}:{reach_port}/"))
        .collect()
}

const MARK: &str = "<svg class=\"mark\" width=\"32\" height=\"32\" viewBox=\"4 3 24 24\" \
fill=\"none\" stroke=\"currentColor\" stroke-linecap=\"round\" aria-hidden=\"true\">\
<circle cx=\"16\" cy=\"7.5\" r=\"1.9\" fill=\"currentColor\" stroke=\"none\"/>\
<path d=\"M9.25 20.75C9.25 15.25 12 12.75 16 12.75C20 12.75 22.75 15.25 22.75 20.75\" stroke-width=\"2.2\"/>\
<path d=\"M6.5 20.75H25.5\" stroke-width=\"2.2\"/><path d=\"M10.5 24.75H21.5\" stroke-width=\"1.8\" opacity=\"0.7\"/></svg>";

const PAGE_CSS: &str = "\
:root{color-scheme:light dark;--bg:#f4f6f9;--card:#ffffff;--ink:#141a24;--soft:#556070;\
--ink-2:#556070;--line:#d5dbe4;--border-strong:#6e7b8f;--accent:#2c6be0;--on-accent:#ffffff;\
--alert:#fdecea;--alert-ink:#8a1c12}\
@media (prefers-color-scheme:dark){:root{--bg:#0e131b;--card:#151b25;--ink:#e8edf5;\
--soft:#9aa6b8;--ink-2:#9aa6b8;--line:#2a3446;--border-strong:#5d6d85;--accent:#5b9cf6;\
--on-accent:#0e131b;--alert:#3a1a1a;--alert-ink:#ffb4a8}}\
*{box-sizing:border-box}\
body{margin:0;min-height:100vh;display:grid;place-items:center;padding:24px 16px;\
background:var(--bg);color:var(--ink);font:16px/1.5 system-ui,-apple-system,\"Segoe UI\",sans-serif}\
main{width:100%;max-width:400px;background:var(--card);border:1px solid var(--line);\
border-radius:16px;padding:28px 24px}\
.mark{color:var(--accent);display:block;margin-bottom:12px}\
h1{font-size:1.4rem;margin:0 0 4px}\
.sub{margin:0 0 20px;color:var(--soft)}\
.alert{margin:0 0 18px;padding:10px 12px;border-radius:10px;background:var(--alert);color:var(--alert-ink)}\
label{display:block;font-weight:600;margin:0 0 6px}\
input{width:100%;font:inherit;padding:10px 12px;border-radius:10px;border:1px solid var(--border-strong);\
background:var(--bg);color:var(--ink)}\
input::placeholder{color:var(--ink-2);opacity:1}\
input:focus-visible,button:focus-visible{outline:2px solid var(--accent);outline-offset:2px}\
#code{font-size:1.5rem;letter-spacing:0.18em;text-align:center;font-variant-numeric:tabular-nums}\
.field{margin-bottom:18px}\
.help{margin:6px 0 0;font-size:0.875rem;color:var(--soft)}\
button{width:100%;font:inherit;font-weight:600;padding:12px;border:0;border-radius:10px;\
background:var(--accent);color:var(--on-accent);cursor:pointer}\
footer{margin-top:18px;font-size:0.875rem;color:var(--soft);text-align:center}";

/// A code as the main machine shows it: six digits as `123 456`; anything
/// else is kept as given, cut to seven characters.
fn grouped_code(code: &str) -> String {
    let digits: String = code
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '-')
        .collect();
    if digits.len() == 6 && digits.bytes().all(|b| b.is_ascii_digit()) {
        format!("{} {}", &digits[..3], &digits[3..])
    } else {
        code.chars().take(7).collect()
    }
}

/// The /pair page: plain HTML and CSS, no scripts and nothing fetched.
pub fn pair_page(code_prefill: &str, error: Option<PairError>) -> String {
    let alert = error.map_or(String::new(), |e| {
        format!(
            "<p class=\"alert\" role=\"alert\">{}</p>",
            html(e.message())
        )
    });
    let code = grouped_code(code_prefill);
    format!(
        "<!doctype html>\n<html lang=\"en-GB\"><head><meta charset=\"utf-8\">\
<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\
<title>Pair with Zenith</title><style>{PAGE_CSS}</style></head><body><main>{MARK}\
<h1>Pair with Zenith</h1><p class=\"sub\">Enter the six-digit code shown on your main machine.</p>\
{alert}<form method=\"post\" action=\"/pair\">\
<div class=\"field\"><label for=\"code\">Pairing code</label>\
<input id=\"code\" name=\"code\" inputmode=\"numeric\" autocomplete=\"one-time-code\" \
maxlength=\"7\" placeholder=\"000 000\" required value=\"{}\"></div>\
<div class=\"field\"><label for=\"device_name\">Device name</label>\
<input id=\"device_name\" name=\"device_name\" type=\"text\" maxlength=\"{NAME_MAX}\" \
placeholder=\"Phone or browser name\" required aria-describedby=\"name-help\">\
<p class=\"help\" id=\"name-help\">Shown in Devices and reach so you can recognise it later.</p></div>\
<button type=\"submit\">Pair this device</button></form>\
<footer>Stays on your network. You can remove this device at any time.</footer></main></body></html>\n",
        html(&code)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha256_matches_the_standard_vectors() {
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        // Two blocks (56 bytes of message pushes the length into a second block).
        assert_eq!(
            sha256_hex(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
        );
    }

    #[test]
    fn codes_are_six_digits() {
        for _ in 0..200 {
            let c = six_digits().unwrap();
            assert_eq!(c.len(), 6);
            assert!(c.bytes().all(|b| b.is_ascii_digit()));
        }
    }

    fn scratch() -> PathBuf {
        std::env::temp_dir().join(format!("zenithd-devices-{}", crate::util::random_token()))
    }

    #[test]
    fn pairing_is_single_use_rate_limited_and_stores_only_hashes() {
        let home = scratch();
        let (mut store, note) = DeviceStore::load(&home);
        assert!(note.is_none());
        for _ in 0..MAX_FAILS {
            assert_eq!(store.pair("123456", "Pixel"), Err(PairError::Invalid));
        }
        assert_eq!(store.pair("123456", "Pixel"), Err(PairError::RateLimited));
        let code = store.new_code().unwrap();
        assert_eq!(store.pair(&code, "  "), Err(PairError::NoName));
        let spaced = format!("{} {}", &code[..3], &code[3..]);
        let (token, device) = store.pair(&spaced, " Pixel\n8 ").unwrap();
        assert_eq!(device.name, "Pixel 8");
        assert_eq!(store.pair(&code, "Again"), Err(PairError::Invalid));
        assert_eq!(store.verify(&token), Some(device.id.clone()));
        let file = fs::read_to_string(home.join("records/devices.json")).unwrap();
        assert!(!file.contains(&token));
        assert!(file.contains(&sha256_hex(token.as_bytes())));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(home.join("records/devices.json"))
                .unwrap()
                .permissions()
                .mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        let (mut again, _) = DeviceStore::load(&home);
        assert_eq!(again.verify(&token), Some(device.id.clone()));
        assert!(again.revoke(&device.id).unwrap());
        assert_eq!(again.verify(&token), None);
        fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn a_damaged_file_is_set_aside() {
        let home = scratch();
        fs::create_dir_all(home.join("records")).unwrap();
        fs::write(home.join("records/devices.json"), "{not json").unwrap();
        let (store, note) = DeviceStore::load(&home);
        assert!(store.devices().is_empty());
        assert!(note.unwrap().contains("damaged"));
        let kept = fs::read_dir(home.join("records"))
            .unwrap()
            .filter_map(Result::ok)
            .any(|e| {
                e.file_name()
                    .to_string_lossy()
                    .starts_with("devices.json.damaged-")
            });
        assert!(kept);
        fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn an_unreadable_file_is_never_written_over() {
        let home = scratch();
        let file = home.join("records/devices.json");
        // A folder where the file should be reads as an error other than NotFound.
        fs::create_dir_all(&file).unwrap();
        let (mut store, note) = DeviceStore::load(&home);
        assert!(note.unwrap().contains("Pairing is paused"));
        let code = store.new_code().unwrap();
        assert_eq!(store.pair(&code, "Pixel"), Err(PairError::Unsaved));
        assert!(file.is_dir(), "nothing was written over it");
        fs::remove_dir_all(&home).unwrap();
    }

    fn ips(list: &[&str]) -> Vec<Ipv4Addr> {
        list.iter().map(|s| s.parse().unwrap()).collect()
    }

    #[test]
    fn addresses_sort_default_route_then_home_network_and_drop_public() {
        let found = ips(&[
            "100.101.1.2",
            "8.8.8.8",
            "192.168.1.9",
            "172.17.0.1",
            "10.0.0.2",
            "127.0.0.1",
            "169.254.3.4",
        ]);
        let route = "192.168.1.9".parse().ok();
        assert_eq!(
            urls_for(&order_ips(found.clone(), route), 47861),
            [
                "http://192.168.1.9:47861/",
                "http://10.0.0.2:47861/",
                "http://172.17.0.1:47861/",
                "http://100.101.1.2:47861/",
            ]
        );
        assert_eq!(
            order_ips(found.clone(), "8.8.4.4".parse().ok()),
            ips(&["10.0.0.2", "172.17.0.1", "192.168.1.9", "100.101.1.2"]),
            "a public default route is not offered"
        );
        assert!(is_allowed_peer("192.168.1.20".parse().unwrap()));
        assert!(is_allowed_peer("100.90.1.1".parse().unwrap()));
        assert!(is_allowed_peer("127.0.0.1".parse().unwrap()));
        assert!(is_allowed_peer("::1".parse().unwrap()));
        assert!(is_allowed_peer("::ffff:10.1.2.3".parse().unwrap()));
        assert!(!is_allowed_peer("8.8.8.8".parse().unwrap()));
        assert!(!is_allowed_peer("::ffff:8.8.8.8".parse().unwrap()));
        assert!(!is_allowed_peer("2001:db8::1".parse().unwrap()));
        assert_eq!(urls_for(&[], 5), ["http://127.0.0.1:5/"]);
        assert!(is_reachable_private("172.20.1.1".parse().unwrap()));
        assert!(!is_reachable_private("172.32.1.1".parse().unwrap()));
        assert!(is_reachable_private("100.64.0.1".parse().unwrap()));
        assert!(!is_reachable_private("100.128.0.1".parse().unwrap()));
        for ip in discover_ips() {
            assert!(is_reachable_private(ip));
        }
        let sample = "\
Ethernet adapter Ethernet:\r\n\
   IPv4 Address. . . . . . . . . . . : 192.168.1.42(Preferred)\r\n\
   Subnet Mask . . . . . . . . . . . : 255.255.255.0\r\n\
   Default Gateway . . . . . . . . . : 192.168.1.1\r\n\
Wireless LAN adapter Wi-Fi:\r\n\
   IPv4-Adresse  . . . . . . . . . . : 10.0.0.15(Bevorzugt)\r\n";
        assert_eq!(
            parse_ipconfig_ipv4(sample),
            ips(&["192.168.1.42", "10.0.0.15"])
        );
    }

    #[test]
    fn the_pair_page_escapes_and_shows_errors() {
        let page = pair_page("<b>", Some(PairError::Expired));
        assert!(page.contains("value=\"&lt;b&gt;\""));
        assert!(page.contains("role=\"alert\""));
        assert!(page.contains("That code has expired."));
        assert!(!page.contains("<script"));
        assert!(!pair_page("", None).contains("role=\"alert\""));
        assert!(pair_page("123456", None).contains("value=\"123 456\""));
        assert!(pair_page("123-456", None).contains("value=\"123 456\""));
        assert!(pair_page("", None).contains("::placeholder{color:var(--ink-2);opacity:1}"));
    }
}
