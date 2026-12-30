//! Bagian bersama Copas: lokasi berkas, pengaturan, riwayat, dan alat salin/tempel.

use serde::{Deserialize, Serialize};
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::os::unix::io::AsRawFd;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const APP_ID: &str = "io.github.copas.Panel";

// ------------------------------------------------------------------ lokasi

fn home() -> PathBuf {
    PathBuf::from(std::env::var("HOME").unwrap_or_else(|_| "/tmp".into()))
}

fn xdg(var: &str, fallback: &[&str]) -> PathBuf {
    match std::env::var(var) {
        Ok(v) if !v.is_empty() => PathBuf::from(v),
        _ => {
            let mut p = home();
            for f in fallback {
                p.push(f);
            }
            p
        }
    }
}

pub fn data_dir() -> PathBuf {
    xdg("XDG_DATA_HOME", &[".local", "share"]).join("copas")
}
pub fn config_dir() -> PathBuf {
    xdg("XDG_CONFIG_HOME", &[".config"]).join("copas")
}
pub fn cache_dir() -> PathBuf {
    xdg("XDG_CACHE_HOME", &[".cache"]).join("copas")
}
pub fn history_file() -> PathBuf {
    data_dir().join("history.json")
}
pub fn image_dir() -> PathBuf {
    data_dir().join("images")
}
pub fn config_file() -> PathBuf {
    config_dir().join("config.json")
}
pub fn log_file() -> PathBuf {
    cache_dir().join("daemon.log")
}
pub fn state_file() -> PathBuf {
    data_dir().join("daemon-state.json")
}
pub fn daemon_lock_file() -> PathBuf {
    data_dir().join(".daemon.lock")
}

pub fn ensure_dirs() {
    for d in [data_dir(), image_dir()] {
        let _ = fs::create_dir_all(&d);
        let _ = fs::set_permissions(&d, fs::Permissions::from_mode(0o700));
    }
}

// ------------------------------------------------------------------ util

pub fn now() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0)
}

fn local_time_string(ts: f64, fmt: &str) -> String {
    let t = ts as libc::time_t;
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    unsafe { libc::localtime_r(&t, &mut tm) };
    let mut buf = [0u8; 64];
    let cfmt = std::ffi::CString::new(fmt).unwrap();
    let n = unsafe { libc::strftime(buf.as_mut_ptr() as *mut libc::c_char, buf.len(), cfmt.as_ptr(), &tm) };
    String::from_utf8_lossy(&buf[..n]).into_owned()
}

pub fn log(msg: &str) {
    let line = format!("{} {}", local_time_string(now(), "%Y-%m-%d %H:%M:%S"), msg);
    let _ = fs::create_dir_all(cache_dir());
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(log_file()) {
        let _ = writeln!(f, "{}", line);
    }
    if std::env::var_os("COPAS_DEBUG").is_some() {
        eprintln!("{}", line);
    }
}

pub fn have(cmd: &str) -> bool {
    if let Some(paths) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&paths) {
            let p = dir.join(cmd);
            if let Ok(m) = fs::metadata(&p) {
                if m.is_file() && m.permissions().mode() & 0o111 != 0 {
                    return true;
                }
            }
        }
    }
    false
}

pub fn env(name: &str) -> String {
    std::env::var(name).unwrap_or_default()
}

pub fn session_type() -> &'static str {
    let st = env("XDG_SESSION_TYPE").to_lowercase();
    if st == "wayland" {
        return "wayland";
    }
    if st == "x11" {
        return "x11";
    }
    if !env("WAYLAND_DISPLAY").is_empty() {
        "wayland"
    } else {
        "x11"
    }
}

pub fn is_wayland() -> bool {
    session_type() == "wayland" && !env("WAYLAND_DISPLAY").is_empty()
}

pub fn desktop_name() -> String {
    let d = env("XDG_CURRENT_DESKTOP");
    if d.is_empty() { env("DESKTOP_SESSION") } else { d }.to_lowercase()
}

/// Jalankan perintah dan ambil stdout-nya (dengan batas waktu).
pub fn run_capture(cmd: &str, args: &[&str], timeout: Duration) -> Option<Vec<u8>> {
    let mut child = Command::new(cmd)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut out = child.stdout.take()?;
    let reader = std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = out.read_to_end(&mut buf);
        buf
    });
    let start = std::time::Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if start.elapsed() > timeout => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(5)),
            Err(_) => return None,
        }
    }
    reader.join().ok()
}

/// Jalankan perintah dengan data di stdin, tanpa menunggu stdout
/// (xclip dan wl-copy tetap hidup di latar sebagai pemilik clipboard).
pub fn run_with_input(cmd: &str, args: &[&str], input: &[u8]) -> bool {
    let child = Command::new(cmd)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
    let mut child = match child {
        Ok(c) => c,
        Err(_) => return false,
    };
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(input);
    }
    child.wait().map(|s| s.success()).unwrap_or(false)
}

pub fn run_quiet(cmd: &str, args: &[&str]) -> bool {
    Command::new(cmd)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

// ------------------------------------------------------------------ pengaturan

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub max_items: usize,
    pub auto_paste: bool,
    pub paste_delay_ms: u64,
    pub max_text_bytes: usize,
    pub max_image_bytes: usize,
    pub save_images: bool,
    pub skip_sensitive: bool,
    pub terminal_classes: Vec<String>,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            max_items: 100,
            auto_paste: true,
            paste_delay_ms: 180,
            max_text_bytes: 2_000_000,
            max_image_bytes: 25_000_000,
            save_images: true,
            skip_sensitive: true,
            terminal_classes: [
                "gnome-terminal", "gnome-terminal-server", "kgx", "org.gnome.console", "ptyxis",
                "konsole", "xfce4-terminal", "mate-terminal", "lxterminal", "qterminal", "tilix",
                "terminator", "alacritty", "kitty", "wezterm", "org.wezfurlong.wezterm", "xterm",
                "uxterm", "urxvt", "rxvt", "st", "st-256color", "terminology", "guake", "tilda",
                "yakuake", "foot", "deepin-terminal", "cool-retro-term", "blackbox",
                "com.raggesilver.blackbox",
            ]
            .iter()
            .map(|s| s.to_string())
            .collect(),
        }
    }
}

pub fn load_config() -> Config {
    match fs::read_to_string(config_file()) {
        Ok(s) => serde_json::from_str(&s).unwrap_or_else(|e| {
            log(&format!("config tidak terbaca: {}", e));
            Config::default()
        }),
        Err(_) => Config::default(),
    }
}

// ------------------------------------------------------------------ riwayat

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Item {
    pub id: String,
    pub kind: String, // "text" | "image"
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mime: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<u64>,
    #[serde(default)]
    pub hash: String,
    #[serde(default)]
    pub ts: f64,
    #[serde(default)]
    pub pinned: bool,
}

impl Item {
    pub fn text(&self) -> &str {
        self.text.as_deref().unwrap_or("")
    }
    pub fn image_path(&self) -> PathBuf {
        image_dir().join(self.file.as_deref().unwrap_or(""))
    }
    pub fn is_image(&self) -> bool {
        self.kind == "image"
    }
}

#[derive(Serialize, Deserialize, Default)]
struct HistoryFile {
    #[serde(default)]
    version: u32,
    #[serde(default)]
    items: Vec<Item>,
}

struct Lock(File);

impl Lock {
    fn new() -> Option<Lock> {
        let f = OpenOptions::new()
            .create(true)
            .read(true)
            .write(true)
            .mode(0o600)
            .open(data_dir().join(".history.lock"))
            .ok()?;
        unsafe { libc::flock(f.as_raw_fd(), libc::LOCK_EX) };
        Some(Lock(f))
    }
}

impl Drop for Lock {
    fn drop(&mut self) {
        unsafe { libc::flock(self.0.as_raw_fd(), libc::LOCK_UN) };
    }
}

fn random_id() -> String {
    let mut seed = format!("{}{}{:?}", now(), std::process::id(), std::thread::current().id());
    if let Ok(mut f) = File::open("/dev/urandom") {
        let mut b = [0u8; 16];
        if f.read_exact(&mut b).is_ok() {
            seed.push_str(&format!("{:?}", b));
        }
    }
    sha1_smol::Sha1::from(seed).digest().to_string()[..12].to_string()
}

pub fn sha1_hex(data: &[u8]) -> String {
    sha1_smol::Sha1::from(data).digest().to_string()
}

pub struct Store {
    pub cfg: Config,
}

impl Store {
    pub fn new(cfg: Config) -> Store {
        ensure_dirs();
        Store { cfg }
    }

    fn read(&self) -> Vec<Item> {
        match fs::read(history_file()) {
            Ok(b) => match serde_json::from_slice::<HistoryFile>(&b) {
                Ok(h) => h.items,
                Err(e) => {
                    log(&format!("history.json rusak, disimpan cadangannya: {}", e));
                    let _ = fs::copy(history_file(), data_dir().join("history.json.broken"));
                    Vec::new()
                }
            },
            Err(_) => Vec::new(),
        }
    }

    fn write(&self, items: &[Item]) {
        let tmp = data_dir().join(format!(".history.{}.tmp", std::process::id()));
        let data = serde_json::to_vec(&HistoryFile { version: 1, items: items.to_vec() }).unwrap_or_default();
        let ok = OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .mode(0o600)
            .open(&tmp)
            .and_then(|mut f| f.write_all(&data));
        if ok.is_ok() {
            let _ = fs::set_permissions(&tmp, fs::Permissions::from_mode(0o600));
            let _ = fs::rename(&tmp, history_file());
        } else {
            let _ = fs::remove_file(&tmp);
        }
    }

    /// Disematkan dulu, lalu terbaru.
    pub fn items(&self) -> Vec<Item> {
        let _l = Lock::new();
        let mut items = self.read();
        items.sort_by(|a, b| {
            b.pinned.cmp(&a.pinned).then(b.ts.partial_cmp(&a.ts).unwrap_or(std::cmp::Ordering::Equal))
        });
        items
    }

    fn prune(&self, items: Vec<Item>) -> Vec<Item> {
        let limit = self.cfg.max_items.max(1);
        let mut count = 0;
        items
            .into_iter()
            .filter(|it| {
                if it.pinned {
                    true
                } else if count < limit {
                    count += 1;
                    true
                } else {
                    false
                }
            })
            .collect()
    }

    fn insert(&self, mut item: Item) -> Item {
        {
            let _l = Lock::new();
            let items = self.read();
            let mut rest = Vec::with_capacity(items.len() + 1);
            for it in items {
                if it.hash == item.hash {
                    item.pinned |= it.pinned;
                    item.id = it.id;
                } else {
                    rest.push(it);
                }
            }
            let mut all = vec![item.clone()];
            all.extend(rest);
            let all = self.prune(all);
            self.write(&all);
        }
        self.cleanup_images();
        item
    }

    pub fn add_text(&self, text: &str) -> Option<Item> {
        if text.trim().is_empty() {
            return None;
        }
        if text.len() > self.cfg.max_text_bytes {
            log(&format!("teks terlalu besar ({} byte), dilewati", text.len()));
            return None;
        }
        Some(self.insert(Item {
            id: random_id(),
            kind: "text".into(),
            text: Some(text.to_string()),
            file: None,
            mime: None,
            size: None,
            hash: format!("t{}", sha1_hex(text.as_bytes())),
            ts: now(),
            pinned: false,
        }))
    }

    pub fn add_image(&self, data: &[u8], ext: &str) -> Option<Item> {
        if !self.cfg.save_images || data.is_empty() {
            return None;
        }
        if data.len() > self.cfg.max_image_bytes {
            log(&format!("gambar terlalu besar ({} byte), dilewati", data.len()));
            return None;
        }
        let ext: String = ext.to_lowercase().chars().filter(|c| c.is_ascii_alphanumeric()).take(5).collect();
        let ext = if ext.is_empty() { "png".to_string() } else { ext };
        let digest = sha1_hex(data);
        let name = format!("{}.{}", digest, ext);
        let path = image_dir().join(&name);
        if !path.exists() {
            let tmp = image_dir().join(format!(".img.{}.tmp", std::process::id()));
            let ok = OpenOptions::new()
                .create(true)
                .write(true)
                .truncate(true)
                .mode(0o600)
                .open(&tmp)
                .and_then(|mut f| f.write_all(data));
            if ok.is_err() || fs::rename(&tmp, &path).is_err() {
                let _ = fs::remove_file(&tmp);
                return None;
            }
        }
        let mime = format!("image/{}", if ext == "jpg" { "jpeg" } else { ext.as_str() });
        Some(self.insert(Item {
            id: random_id(),
            kind: "image".into(),
            text: None,
            file: Some(name),
            mime: Some(mime),
            size: Some(data.len() as u64),
            hash: format!("i{}", digest),
            ts: now(),
            pinned: false,
        }))
    }

    fn cleanup_images(&self) {
        let used: Vec<String> = {
            let _l = Lock::new();
            self.read().into_iter().filter_map(|i| if i.is_image() { i.file } else { None }).collect()
        };
        if let Ok(rd) = fs::read_dir(image_dir()) {
            for e in rd.flatten() {
                let n = e.file_name().to_string_lossy().into_owned();
                if !n.starts_with('.') && !used.contains(&n) {
                    let _ = fs::remove_file(e.path());
                }
            }
        }
    }

    fn modify<F: FnOnce(&mut Vec<Item>)>(&self, f: F) {
        {
            let _l = Lock::new();
            let mut items = self.read();
            f(&mut items);
            self.write(&items);
        }
        self.cleanup_images();
    }

    pub fn remove(&self, id: &str) {
        self.modify(|v| v.retain(|i| i.id != id));
    }
    pub fn set_pinned(&self, id: &str, pinned: bool) {
        self.modify(|v| v.iter_mut().filter(|i| i.id == id).for_each(|i| i.pinned = pinned));
    }
    pub fn clear(&self, keep_pinned: bool) {
        self.modify(|v| v.retain(|i| keep_pinned && i.pinned));
    }
    pub fn touch(&self, id: &str) {
        let t = now();
        self.modify(|v| v.iter_mut().filter(|i| i.id == id).for_each(|i| i.ts = t));
    }
}

// ------------------------------------------------------------------ jenis isi

pub const TEXT_TYPES: &[&str] =
    &["utf8_string", "text/plain;charset=utf-8", "text/plain", "string", "text", "compound_text"];
pub const IMAGE_TYPES: &[&str] =
    &["image/png", "image/jpeg", "image/gif", "image/webp", "image/bmp", "image/tiff"];

#[derive(Debug, PartialEq)]
pub enum Kind {
    Skip,
    Sensitive,
    Text(String),
    Image(String),
}

/// Tentukan apa yang disimpan dari daftar tipe di clipboard. Nilai yang
/// dikembalikan memakai ejaan asli tipe tersebut. Teks diutamakan kalau ada
/// teks biasa (supaya sel spreadsheet tidak tersimpan sebagai gambar).
pub fn pick_kind<S: AsRef<str>>(types: &[S]) -> Kind {
    let list: Vec<(String, String)> = types
        .iter()
        .map(|t| t.as_ref().trim().to_string())
        .filter(|t| !t.is_empty())
        .map(|t| (t.to_lowercase(), t))
        .collect();
    if list.iter().any(|(l, _)| l == "x-kde-passwordmanagerhint") {
        return Kind::Sensitive;
    }
    for want in TEXT_TYPES {
        if let Some((_, orig)) = list.iter().find(|(l, _)| l == want) {
            return Kind::Text(orig.clone());
        }
    }
    for want in IMAGE_TYPES {
        if let Some((_, orig)) = list.iter().find(|(l, _)| l == want) {
            return Kind::Image(orig.clone());
        }
    }
    if let Some((_, orig)) = list.iter().find(|(l, _)| l.starts_with("image/")) {
        return Kind::Image(orig.clone());
    }
    Kind::Skip
}

// ------------------------------------------------------------------ status daemon

pub fn write_state(backend: &str) {
    let s = serde_json::json!({"pid": std::process::id(), "started": now(), "backend": backend});
    let _ = fs::write(state_file(), s.to_string());
}

pub fn read_state_backend() -> String {
    fs::read_to_string(state_file())
        .ok()
        .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
        .and_then(|v| v.get("backend").and_then(|b| b.as_str()).map(|s| s.to_string()))
        .unwrap_or_default()
}

pub fn daemon_running() -> bool {
    let f = match OpenOptions::new().read(true).write(true).open(daemon_lock_file()) {
        Ok(f) => f,
        Err(_) => return false,
    };
    let r = unsafe { libc::flock(f.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) };
    if r == 0 {
        unsafe { libc::flock(f.as_raw_fd(), libc::LOCK_UN) };
        false
    } else {
        true
    }
}

// ------------------------------------------------------------------ teks

pub fn human_time(ts: f64) -> String {
    let d = now() - ts;
    if d < 60.0 {
        "baru saja".into()
    } else if d < 3600.0 {
        format!("{} mnt lalu", (d / 60.0) as u64)
    } else if d < 86400.0 {
        format!("{} jam lalu", (d / 3600.0) as u64)
    } else if d < 2.0 * 86400.0 {
        "kemarin".into()
    } else {
        local_time_string(ts, "%d/%m/%Y")
    }
}

pub fn preview_text(text: &str, max_lines: usize, max_chars: usize) -> String {
    let t = text.replace("\r\n", "\n").replace('\t', "    ");
    let mut lines: Vec<&str> = t.split('\n').collect();
    while !lines.is_empty() && lines[0].trim().is_empty() {
        lines.remove(0);
    }
    let shown: Vec<&str> = lines.iter().take(max_lines).map(|l| l.trim_end()).collect();
    let mut out = shown.join("\n");
    if out.chars().count() > max_chars {
        out = out.chars().take(max_chars).collect::<String>().trim_end().to_string() + "…";
    } else if lines.len() > max_lines {
        out.push_str(" …");
    }
    if out.is_empty() {
        "(spasi kosong)".into()
    } else {
        out
    }
}

// ------------------------------------------------------------------ salin & tempel

/// Taruh item ke clipboard memakai wl-copy / xclip (keduanya tetap hidup di latar).
pub fn copy_to_clipboard(item: &Item) -> bool {
    let mut wayland = is_wayland();
    if wayland && !env("DISPLAY").is_empty() && have("xclip") && read_state_backend().starts_with("x11") {
        // GNOME Wayland: daemon memakai XWayland, jadi salin lewat X11 juga.
        wayland = false;
    }
    if item.is_image() {
        let data = match fs::read(item.image_path()) {
            Ok(d) => d,
            Err(_) => return false,
        };
        let mime = item.mime.clone().unwrap_or_else(|| "image/png".into());
        if wayland && have("wl-copy") {
            return run_with_input("wl-copy", &["--type", &mime], &data);
        }
        if have("xclip") {
            return run_with_input("xclip", &["-selection", "clipboard", "-t", &mime, "-i"], &data);
        }
        return false;
    }
    let data = item.text().as_bytes();
    if wayland && have("wl-copy") {
        return run_with_input("wl-copy", &[], data);
    }
    if have("xclip") {
        return run_with_input("xclip", &["-selection", "clipboard", "-i"], data);
    }
    if have("xsel") {
        return run_with_input("xsel", &["--clipboard", "--input"], data);
    }
    false
}

pub fn x11_active_window() -> Option<String> {
    if !have("xdotool") {
        return None;
    }
    let out = run_capture("xdotool", &["getactivewindow"], Duration::from_secs(2))?;
    let s = String::from_utf8_lossy(&out).trim().to_string();
    if !s.is_empty() && s.chars().all(|c| c.is_ascii_digit()) {
        Some(s)
    } else {
        None
    }
}

pub fn x11_window_class(wid: &str) -> String {
    if have("xprop") {
        if let Some(out) = run_capture("xprop", &["-id", wid, "WM_CLASS"], Duration::from_secs(2)) {
            let t = String::from_utf8_lossy(&out);
            if let Some((_, v)) = t.split_once('=') {
                return v.replace(['"', ' ', '\n'], "").to_lowercase();
            }
        }
    }
    run_capture("xdotool", &["getwindowclassname", wid], Duration::from_secs(2))
        .map(|o| String::from_utf8_lossy(&o).trim().to_lowercase())
        .unwrap_or_default()
}

pub fn is_terminal(wm_class: &str, cfg: &Config) -> bool {
    wm_class
        .split(',')
        .filter(|p| !p.is_empty())
        .any(|p| cfg.terminal_classes.iter().any(|t| t.to_lowercase() == p))
}

pub fn ydotool_ready() -> bool {
    if !have("ydotool") {
        return false;
    }
    let mut c = Vec::new();
    let s = env("YDOTOOL_SOCKET");
    if !s.is_empty() {
        c.push(s);
    }
    c.push(format!("/run/user/{}/.ydotool_socket", unsafe { libc::getuid() }));
    c.push("/tmp/.ydotool_socket".into());
    c.iter().any(|p| Path::new(p).exists())
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum PasteMethod {
    Xdotool,
    Wtype,
    Ydotool,
}

pub fn autopaste_method() -> Option<PasteMethod> {
    if is_wayland() {
        let d = desktop_name();
        if have("wtype") && !d.contains("gnome") && !d.contains("kde") {
            return Some(PasteMethod::Wtype);
        }
        if ydotool_ready() {
            return Some(PasteMethod::Ydotool);
        }
        return None;
    }
    if have("xdotool") {
        Some(PasteMethod::Xdotool)
    } else {
        None
    }
}

pub fn send_paste(method: PasteMethod, prev_window: Option<&str>, terminal: bool) -> bool {
    match method {
        PasteMethod::Xdotool => {
            if let Some(w) = prev_window {
                run_quiet("xdotool", &["windowactivate", "--sync", w]);
            }
            let keys = if terminal { "ctrl+shift+v" } else { "ctrl+v" };
            run_quiet("xdotool", &["key", "--clearmodifiers", keys])
        }
        PasteMethod::Wtype => {
            if run_quiet("wtype", &["-M", "ctrl", "-k", "v", "-m", "ctrl"]) {
                true
            } else if ydotool_ready() {
                send_paste(PasteMethod::Ydotool, None, false)
            } else {
                false
            }
        }
        // 29 = KEY_LEFTCTRL, 47 = KEY_V
        PasteMethod::Ydotool => run_quiet("ydotool", &["key", "29:1", "47:1", "47:0", "29:0"]),
    }
}

// ------------------------------------------------------------------ perintah CLI

pub fn cmd_list(json: bool) -> i32 {
    let items = Store::new(load_config()).items();
    if json {
        println!("{}", serde_json::to_string_pretty(&items).unwrap_or_default());
        return 0;
    }
    if items.is_empty() {
        println!("(riwayat kosong)");
    }
    for (n, it) in items.iter().enumerate() {
        let mark = if it.pinned { "*" } else { " " };
        let body = if it.is_image() {
            format!("[gambar, {} KB]", (it.size.unwrap_or(0) / 1024).max(1))
        } else {
            preview_text(it.text(), 1, 70)
        };
        println!("{:3}{} {:<12} {}", n + 1, mark, human_time(it.ts), body);
    }
    0
}

pub fn cmd_clear(all: bool) -> i32 {
    Store::new(load_config()).clear(!all);
    println!("Riwayat dihapus{}.", if all { "" } else { " (yang disematkan tetap ada)" });
    0
}

pub fn cmd_status() -> i32 {
    let running = daemon_running();
    println!("Copas {}", VERSION);
    if running {
        println!("Daemon      : berjalan ({})", read_state_backend());
    } else {
        println!("Daemon      : TIDAK berjalan");
    }
    let d = desktop_name();
    println!("Sesi        : {}, desktop: {}", session_type(), if d.is_empty() { "?" } else { &d });
    println!(
        "Riwayat     : {} item di {}",
        Store::new(load_config()).items().len(),
        history_file().display()
    );
    match autopaste_method() {
        Some(m) => println!("Tempel otom.: {:?}", m),
        None => println!("Tempel otom.: tidak tersedia (pilih item lalu tekan Ctrl+V sendiri)"),
    }
    let tools = ["wl-paste", "wl-copy", "xclip", "xdotool", "xprop", "wtype", "ydotool"];
    let t: Vec<String> =
        tools.iter().map(|t| format!("{} {}", t, if have(t) { "ok" } else { "-" })).collect();
    println!("Alat        : {}", t.join(", "));
    println!("Konfigurasi : {}", config_file().display());
    println!("Log         : {}", log_file().display());
    0
}

// ------------------------------------------------------------------ uji

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;
    static ENV_LOCK: Mutex<()> = Mutex::new(());

    fn setup() -> (std::sync::MutexGuard<'static, ()>, Store) {
        let g = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("copas-test-{}", random_id()));
        std::env::set_var("XDG_DATA_HOME", dir.join("data"));
        std::env::set_var("XDG_CONFIG_HOME", dir.join("cfg"));
        std::env::set_var("XDG_CACHE_HOME", dir.join("cache"));
        let cfg = Config { max_items: 3, ..Config::default() };
        (g, Store::new(cfg))
    }

    fn texts(s: &Store) -> Vec<String> {
        s.items().iter().map(|i| i.text().to_string()).collect()
    }

    #[test]
    fn order_and_dedupe() {
        let (_g, s) = setup();
        s.add_text("a");
        s.add_text("b");
        s.add_text("a");
        assert_eq!(texts(&s), vec!["a", "b"]);
        assert!(s.add_text("  \n").is_none());
    }

    #[test]
    fn limit_keeps_pinned() {
        let (_g, s) = setup();
        let p = s.add_text("disematkan").unwrap();
        s.set_pinned(&p.id, true);
        for t in ["1", "2", "3", "4"] {
            s.add_text(t);
        }
        assert_eq!(texts(&s), vec!["disematkan", "4", "3", "2"]);
        s.clear(true);
        assert_eq!(texts(&s), vec!["disematkan"]);
        s.clear(false);
        assert!(texts(&s).is_empty());
    }

    #[test]
    fn images_and_permissions() {
        let (_g, s) = setup();
        let it = s.add_image(b"\x89PNG fake", "png").unwrap();
        assert!(it.image_path().exists());
        s.add_image(b"\x89PNG fake", "png");
        assert_eq!(s.items().len(), 1);
        let mode = fs::metadata(history_file()).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
        s.remove(&it.id);
        assert!(!it.image_path().exists());
    }

    #[test]
    fn sha1_known_value() {
        assert_eq!(sha1_hex(b"abc"), "a9993e364706816aba3e25717850c26c9cd0d89d");
    }

    #[test]
    fn kinds() {
        assert_eq!(pick_kind(&["TARGETS", "UTF8_STRING", "image/png"]), Kind::Text("UTF8_STRING".into()));
        assert_eq!(pick_kind(&["text/html", "image/png"]), Kind::Image("image/png".into()));
        assert_eq!(pick_kind(&["text/plain", "x-kde-passwordManagerHint"]), Kind::Sensitive);
        assert_eq!(pick_kind(&["TARGETS", "TIMESTAMP"]), Kind::Skip);
    }

    #[test]
    fn preview_and_terminal() {
        assert_eq!(preview_text("\n\n  halo\ndunia", 3, 280), "  halo\ndunia");
        assert!(preview_text("a\nb\nc\nd", 3, 280).ends_with('…'));
        let c = Config::default();
        assert!(is_terminal("gnome-terminal-server,gnome-terminal-server", &c));
        assert!(!is_terminal("navigator,firefox", &c));
    }
}
