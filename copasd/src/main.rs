//! copasd: pencatat clipboard Copas yang berjalan di latar belakang.
//! Tidak memakai GTK supaya memakai RAM sekecil mungkin.
//!
//!   copasd daemon [--backend auto|x11|wayland]
//!   copasd store      (dipanggil wl-paste --watch di Wayland)
//!   copasd list [--json] | clear [--all] | status

use copas_core::*;
use std::collections::HashMap;
use std::fs::OpenOptions;
use std::io::Read;
use std::os::unix::fs::OpenOptionsExt;
use std::os::unix::io::AsRawFd;
use std::os::unix::process::CommandExt;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use x11rb::connection::Connection;
use x11rb::protocol::xfixes::{self, ConnectionExt as _};
use x11rb::protocol::xproto::{self, AtomEnum, ConnectionExt as _, CreateWindowAux, EventMask, WindowClass};
use x11rb::protocol::Event;
use x11rb::rust_connection::RustConnection;
use x11rb::NONE;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let cmd = args.get(1).map(|s| s.as_str()).unwrap_or("daemon");
    let has = |f: &str| args.iter().any(|a| a == f);
    let code = match cmd {
        "daemon" => {
            let backend = args
                .iter()
                .position(|a| a == "--backend")
                .and_then(|i| args.get(i + 1).cloned())
                .unwrap_or_else(|| {
                    let e = env("COPAS_BACKEND");
                    if e.is_empty() { "auto".into() } else { e }
                });
            cmd_daemon(&backend.to_lowercase())
        }
        "store" => cmd_store(),
        "list" => cmd_list(has("--json")),
        "clear" => cmd_clear(has("--all")),
        "status" => cmd_status(),
        "--version" | "-V" => {
            println!("copasd {}", VERSION);
            0
        }
        _ => {
            eprintln!("Pemakaian: copasd daemon|store|list|clear|status");
            2
        }
    };
    std::process::exit(code);
}

// ------------------------------------------------------------------ daemon

fn cmd_daemon(backend: &str) -> i32 {
    ensure_dirs();
    let lock = OpenOptions::new()
        .create(true)
        .read(true)
        .write(true)
        .mode(0o600)
        .open(daemon_lock_file());
    let lock = match lock {
        Ok(f) => f,
        Err(e) => {
            eprintln!("Copas: tidak bisa membuat kunci daemon: {}", e);
            return 1;
        }
    };
    if unsafe { libc::flock(lock.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
        println!("Copas daemon sudah berjalan.");
        return 0;
    }
    if std::fs::metadata(log_file()).map(|m| m.len() > 512 * 1024).unwrap_or(false) {
        let _ = std::fs::remove_file(log_file());
    }
    log(&format!(
        "daemon mulai (backend={}, sesi={}, desktop={})",
        backend,
        session_type(),
        desktop_name()
    ));
    if (backend == "auto" || backend == "wayland") && !env("WAYLAND_DISPLAY").is_empty() && have("wl-paste") {
        if run_wayland_watch() {
            return 0;
        }
        if backend == "wayland" {
            eprintln!("wl-paste --watch tidak didukung compositor ini.");
            return 1;
        }
    }
    if env("DISPLAY").is_empty() {
        let msg = "Tidak ada DISPLAY X11/XWayland dan wl-paste --watch tidak bisa dipakai. \
                   Pasang wl-clipboard, atau aktifkan XWayland.";
        log(msg);
        eprintln!("{}", msg);
        return 1;
    }
    let r = run_x11_watch();
    drop(lock);
    r
}

/// Wayland dengan protokol data-control (KDE, Sway, Hyprland, ...).
/// Mengembalikan false kalau tidak didukung (misalnya GNOME).
fn run_wayland_watch() -> bool {
    let me = std::env::current_exe().unwrap_or_else(|_| "copasd".into());
    let mut first = true;
    let mut backoff = 1u64;
    loop {
        let started = Instant::now();
        log(&format!("menjalankan: wl-paste --watch {} store", me.display()));
        let child = unsafe {
            Command::new("wl-paste")
                .arg("--watch")
                .arg(&me)
                .arg("store")
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::piped())
                .pre_exec(|| {
                    // ikut berhenti kalau daemon berhenti
                    libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM);
                    Ok(())
                })
                .spawn()
        };
        let mut child = match child {
            Ok(c) => c,
            Err(e) => {
                log(&format!("wl-paste gagal dijalankan: {}", e));
                return false;
            }
        };
        if first {
            let deadline = Instant::now() + Duration::from_secs(2);
            loop {
                if let Ok(Some(_)) = child.try_wait() {
                    let mut err = String::new();
                    if let Some(mut e) = child.stderr.take() {
                        let _ = e.read_to_string(&mut err);
                    }
                    log(&format!("wl-paste --watch tidak didukung di sini: {}", err.trim()));
                    return false;
                }
                if Instant::now() > deadline {
                    break;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            write_state("wayland (wl-paste --watch)");
            first = false;
        }
        let status = child.wait();
        log(&format!("wl-paste berhenti ({:?}); mulai ulang", status));
        if started.elapsed() > Duration::from_secs(30) {
            backoff = 1;
        }
        std::thread::sleep(Duration::from_secs(backoff));
        backoff = (backoff * 2).min(30);
    }
}

struct X11 {
    conn: RustConnection,
    win: u32,
    clipboard: u32,
    targets: u32,
    incr: u32,
    prop: u32,
    names: HashMap<u32, String>,
    again: bool,
}

impl X11 {
    fn intern(&self, name: &str) -> Option<u32> {
        Some(self.conn.intern_atom(false, name.as_bytes()).ok()?.reply().ok()?.atom)
    }

    fn names_of(&mut self, atoms: &[u32]) -> Vec<String> {
        let missing: Vec<u32> = atoms.iter().copied().filter(|a| !self.names.contains_key(a)).collect();
        let cookies: Vec<_> = missing.iter().map(|a| (*a, self.conn.get_atom_name(*a))).collect();
        for (a, c) in cookies {
            if let Ok(c) = c {
                if let Ok(r) = c.reply() {
                    self.names.insert(a, String::from_utf8_lossy(&r.name).into_owned());
                }
            }
        }
        atoms.iter().filter_map(|a| self.names.get(a).cloned()).collect()
    }

    /// Tunggu event tertentu dengan batas waktu. Pemberitahuan perubahan
    /// clipboard yang datang di tengah jalan dicatat supaya dicek lagi.
    fn wait_for<F: Fn(&Event) -> bool>(&mut self, pred: F, timeout: Duration) -> Option<Event> {
        let _ = self.conn.flush();
        let deadline = Instant::now() + timeout;
        loop {
            match self.conn.poll_for_event() {
                Ok(Some(ev)) => {
                    if pred(&ev) {
                        return Some(ev);
                    }
                    if let Event::XfixesSelectionNotify(_) = ev {
                        self.again = true;
                    }
                }
                Ok(None) => {
                    if Instant::now() > deadline {
                        return None;
                    }
                    std::thread::sleep(Duration::from_millis(2));
                }
                Err(_) => return None,
            }
        }
    }

    /// Minta isi clipboard dalam tipe tertentu (mendukung transfer INCR untuk data besar).
    fn fetch(&mut self, target: u32) -> Option<Vec<u8>> {
        let (win, prop, clip) = (self.win, self.prop, self.clipboard);
        self.conn.delete_property(win, prop).ok()?;
        self.conn.convert_selection(win, clip, target, prop, x11rb::CURRENT_TIME).ok()?;
        let ev = self.wait_for(
            |e| matches!(e, Event::SelectionNotify(n) if n.requestor == win),
            Duration::from_secs(2),
        )?;
        if let Event::SelectionNotify(n) = ev {
            if n.property == NONE {
                return None;
            }
        }
        let r = self.conn.get_property(false, win, prop, AtomEnum::ANY, 0, u32::MAX / 4).ok()?.reply().ok()?;
        if r.type_ == self.incr {
            let mut data = Vec::new();
            self.conn.delete_property(win, prop).ok()?;
            loop {
                self.wait_for(
                    |e| matches!(e, Event::PropertyNotify(p) if p.window == win && p.atom == prop
                        && p.state == xproto::Property::NEW_VALUE),
                    Duration::from_secs(3),
                )?;
                let r = self.conn.get_property(true, win, prop, AtomEnum::ANY, 0, u32::MAX / 4).ok()?.reply().ok()?;
                let _ = self.conn.flush();
                if r.value.is_empty() {
                    break;
                }
                data.extend_from_slice(&r.value);
                if data.len() > 64 * 1024 * 1024 {
                    return None;
                }
            }
            return Some(data);
        }
        let _ = self.conn.delete_property(win, prop);
        Some(r.value)
    }

    fn check(&mut self) {
        self.again = false;
        let store = Store::new(load_config());
        let raw = match self.fetch(self.targets) {
            Some(r) => r,
            None => return,
        };
        let atoms: Vec<u32> =
            raw.chunks_exact(4).map(|c| u32::from_ne_bytes([c[0], c[1], c[2], c[3]])).collect();
        let names = self.names_of(&atoms);
        let kind = match pick_kind(&names) {
            Kind::Sensitive if store.cfg.skip_sensitive => return,
            Kind::Sensitive => {
                if names.iter().any(|n| n == "UTF8_STRING") {
                    Kind::Text("UTF8_STRING".into())
                } else {
                    return;
                }
            }
            k => k,
        };
        match kind {
            Kind::Text(t) => {
                let atom = match self.intern(&t) {
                    Some(a) => a,
                    None => return,
                };
                if let Some(mut data) = self.fetch(atom) {
                    while data.last() == Some(&0) {
                        data.pop();
                    }
                    let text = if t == "STRING" {
                        data.iter().map(|&b| b as char).collect::<String>()
                    } else {
                        String::from_utf8_lossy(&data).into_owned()
                    };
                    store.add_text(&text);
                }
            }
            Kind::Image(t) if store.cfg.save_images => {
                if let Some(atom) = self.intern(&t) {
                    if let Some(data) = self.fetch(atom) {
                        let ext = t.split('/').nth(1).unwrap_or("png").to_string();
                        store.add_image(&data, &ext);
                    }
                }
            }
            _ => {}
        }
    }
}

fn x11_connect() -> Option<RustConnection> {
    // XWayland di GNOME bisa baru menyala saat dipakai; tunggu sebentar kalau perlu.
    for i in 0..30 {
        match x11rb::connect(None) {
            Ok((c, _)) => return Some(c),
            Err(e) => {
                if i == 0 {
                    log(&format!("menunggu layar X11: {}", e));
                }
                std::thread::sleep(Duration::from_secs(1));
            }
        }
    }
    None
}

fn run_x11_watch() -> i32 {
    let conn = match x11_connect() {
        Some(c) => c,
        None => {
            let m = format!("tidak bisa membuka layar X11 (DISPLAY={})", env("DISPLAY"));
            log(&m);
            eprintln!("Copas: {}", m);
            return 1;
        }
    };
    let screen_root = conn.setup().roots[0].root;
    let win = match conn.generate_id() {
        Ok(w) => w,
        Err(_) => return 1,
    };
    let aux = CreateWindowAux::new().event_mask(EventMask::PROPERTY_CHANGE);
    if conn
        .create_window(0, win, screen_root, -10, -10, 1, 1, 0, WindowClass::INPUT_ONLY, 0, &aux)
        .is_err()
    {
        return 1;
    }
    if conn.xfixes_query_version(5, 0).ok().and_then(|c| c.reply().ok()).is_none() {
        log("server X tidak mendukung XFixes");
        eprintln!("Copas: server X tidak mendukung XFixes");
        return 1;
    }
    let mut x = X11 {
        conn,
        win,
        clipboard: 0,
        targets: 0,
        incr: 0,
        prop: 0,
        names: HashMap::new(),
        again: false,
    };
    x.clipboard = x.intern("CLIPBOARD").unwrap_or(0);
    x.targets = x.intern("TARGETS").unwrap_or(0);
    x.incr = x.intern("INCR").unwrap_or(0);
    x.prop = x.intern("COPAS_SELECTION").unwrap_or(0);
    let mask = xfixes::SelectionEventMask::SET_SELECTION_OWNER
        | xfixes::SelectionEventMask::SELECTION_WINDOW_DESTROY
        | xfixes::SelectionEventMask::SELECTION_CLIENT_CLOSE;
    let _ = x.conn.xfixes_select_selection_input(win, x.clipboard, mask);
    let _ = x.conn.flush();
    let wl = !env("WAYLAND_DISPLAY").is_empty();
    write_state(if wl { "x11 lewat XWayland" } else { "x11" });
    log("daemon X11 siap");
    x.check();
    loop {
        let ev = match x.conn.wait_for_event() {
            Ok(e) => e,
            Err(e) => {
                log(&format!("koneksi X11 putus: {}", e));
                return 1;
            }
        };
        let changed = matches!(&ev, Event::XfixesSelectionNotify(n) if n.owner != NONE);
        if changed || x.again {
            // tunggu sebentar: banyak aplikasi mengganti pemilik clipboard beberapa kali beruntun
            std::thread::sleep(Duration::from_millis(100));
            while let Ok(Some(_)) = x.conn.poll_for_event() {}
            x.check();
            if x.again {
                std::thread::sleep(Duration::from_millis(50));
                x.check();
            }
        }
    }
}

// ------------------------------------------------------------------ store (Wayland)

fn cmd_store() -> i32 {
    let mut sink = Vec::new();
    let _ = std::io::stdin().read_to_end(&mut sink); // buang; tipe yang tepat diambil sendiri
    drop(sink);
    let state = env("CLIPBOARD_STATE");
    if state == "nil" || state == "clear" {
        return 0;
    }
    let store = Store::new(load_config());
    if state == "sensitive" && store.cfg.skip_sensitive {
        return 0;
    }
    let types = match run_capture("wl-paste", &["--list-types"], Duration::from_secs(5)) {
        Some(t) => String::from_utf8_lossy(&t).lines().map(|s| s.to_string()).collect::<Vec<_>>(),
        None => return 0,
    };
    let kind = match pick_kind(&types) {
        Kind::Sensitive if store.cfg.skip_sensitive => return 0,
        Kind::Sensitive => Kind::Text("text".into()),
        k => k,
    };
    match kind {
        Kind::Text(_) => {
            if let Some(out) = run_capture("wl-paste", &["--no-newline", "--type", "text"], Duration::from_secs(10)) {
                store.add_text(&String::from_utf8_lossy(&out));
            }
        }
        Kind::Image(t) => {
            if let Some(out) = run_capture("wl-paste", &["--type", &t], Duration::from_secs(20)) {
                let ext = t.split('/').nth(1).unwrap_or("png").to_lowercase();
                store.add_image(&out, &ext);
            }
        }
        _ => {}
    }
    0
}
