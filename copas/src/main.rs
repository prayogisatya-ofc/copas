//! copas: panel riwayat clipboard (Super+V) dan perintah terminal.
//!
//!   copas [show]               buka panel
//!   copas list [--json]        tampilkan riwayat
//!   copas clear [--all]        hapus riwayat
//!   copas status               cek kondisi
//!   copas daemon | store       diteruskan ke copasd

use copas_core::*;
use gtk::prelude::*;
use gtk::{gdk, gdk_pixbuf, gio, glib, pango};
use std::cell::{Cell, RefCell};
use std::os::unix::process::CommandExt;
use std::rc::Rc;
use std::time::Duration;

const CSS: &str = "
.copas-window { border: 1px solid alpha(@theme_fg_color, 0.18); }
.copas-header { padding: 10px 10px 6px 10px; }
.copas-title { font-weight: bold; font-size: 1.05em; }
.copas-list { background: transparent; }
.copas-list row { padding: 8px 10px; border-radius: 8px; margin: 2px 6px; }
.copas-list row:selected { background-color: alpha(@theme_selected_bg_color, 0.85); }
.copas-meta { font-size: 0.82em; opacity: 0.7; }
.copas-hint { font-size: 0.82em; opacity: 0.7; padding: 6px 10px 8px 10px; }
.copas-empty { opacity: 0.7; padding: 30px; }
.copas-mini { padding: 2px 4px; min-height: 0; min-width: 0; }
";

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let cmd = args.get(1).map(|s| s.as_str()).unwrap_or("show");
    let has = |f: &str| args.iter().any(|a| a == f);
    let code = match cmd {
        "show" => run_panel(),
        "list" => cmd_list(has("--json")),
        "clear" => cmd_clear(has("--all")),
        "status" => cmd_status(),
        "daemon" | "store" => exec_copasd(&args[1..]),
        "--version" | "-V" => {
            println!("copas {}", VERSION);
            0
        }
        "-h" | "--help" | "help" => {
            println!("Pemakaian: copas [show|list [--json]|clear [--all]|status|daemon]");
            0
        }
        _ => {
            eprintln!("Perintah tidak dikenal: {}", cmd);
            2
        }
    };
    std::process::exit(code);
}

fn exec_copasd(args: &[String]) -> i32 {
    let mut path = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.join("copasd")));
    if !path.as_ref().map(|p| p.exists()).unwrap_or(false) {
        path = Some("copasd".into());
    }
    let err = std::process::Command::new(path.unwrap()).args(args).exec();
    eprintln!("copasd tidak bisa dijalankan: {}", err);
    1
}

// ------------------------------------------------------------------ panel

struct Panel {
    app: gtk::Application,
    win: gtk::ApplicationWindow,
    search: gtk::SearchEntry,
    listbox: gtk::ListBox,
    scroll: gtk::ScrolledWindow,
    empty: gtk::Label,
    store: Store,
    items: RefCell<Vec<Item>>, // urutan sama dengan baris
    closing: Cell<bool>,
    focused_once: Cell<bool>,
    prev_window: Option<String>,
    paste: Option<PasteMethod>,
}

fn run_panel() -> i32 {
    let cfg = load_config();
    let prev_window = if session_type() == "x11" { x11_active_window() } else { None };
    let paste = if cfg.auto_paste { autopaste_method() } else { None };
    let app = gtk::Application::new(Some(APP_ID), gio::ApplicationFlags::FLAGS_NONE);
    let state: Rc<RefCell<Option<Rc<Panel>>>> = Rc::new(RefCell::new(None));
    let cfg_cell = RefCell::new(Some(cfg));
    let prev_cell = RefCell::new(prev_window);
    app.connect_activate(move |app| {
        if let Some(p) = state.borrow().as_ref() {
            // Super+V ditekan lagi saat panel terbuka: tutup, seperti di Windows.
            p.app.quit();
            return;
        }
        let cfg = cfg_cell.borrow_mut().take().unwrap_or_default();
        let p = build(app, cfg, prev_cell.borrow_mut().take(), paste);
        *state.borrow_mut() = Some(p);
    });
    let empty: [&str; 0] = [];
    app.run_with_args(&empty).into()
}

fn build(app: &gtk::Application, cfg: Config, prev_window: Option<String>, paste: Option<PasteMethod>) -> Rc<Panel> {
    let prov = gtk::CssProvider::new();
    let _ = prov.load_from_data(CSS.as_bytes());
    if let Some(screen) = gdk::Screen::default() {
        gtk::StyleContext::add_provider_for_screen(&screen, &prov, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION);
    }
    let is_x11 = gdk::Display::default()
        .map(|d| d.type_().name().to_lowercase().contains("x11"))
        .unwrap_or(false);

    let win = gtk::ApplicationWindow::new(app);
    win.set_title("Riwayat Clipboard");
    win.set_decorated(false);
    win.set_default_size(440, 540);
    win.set_keep_above(true);
    win.set_skip_taskbar_hint(true);
    win.set_skip_pager_hint(true);
    win.set_type_hint(gdk::WindowTypeHint::Dialog);
    win.set_position(if is_x11 { gtk::WindowPosition::Mouse } else { gtk::WindowPosition::Center });
    win.style_context().add_class("copas-window");

    let outer = gtk::Box::new(gtk::Orientation::Vertical, 0);
    win.add(&outer);

    let header = gtk::Box::new(gtk::Orientation::Vertical, 8);
    header.style_context().add_class("copas-header");
    let top = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    let title = gtk::Label::new(Some("Riwayat Clipboard"));
    title.set_xalign(0.0);
    title.style_context().add_class("copas-title");
    top.pack_start(&title, true, true, 0);
    let clear_btn = gtk::Button::with_label("Hapus semua");
    clear_btn.set_relief(gtk::ReliefStyle::None);
    clear_btn.set_can_focus(false);
    clear_btn.set_tooltip_text(Some("Hapus semua riwayat kecuali yang disematkan"));
    top.pack_end(&clear_btn, false, false, 0);
    header.pack_start(&top, false, false, 0);
    let search = gtk::SearchEntry::new();
    search.set_placeholder_text(Some("Cari…"));
    header.pack_start(&search, false, false, 0);
    outer.pack_start(&header, false, false, 0);

    let scroll = gtk::ScrolledWindow::new(gtk::Adjustment::NONE, gtk::Adjustment::NONE);
    scroll.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
    let listbox = gtk::ListBox::new();
    listbox.style_context().add_class("copas-list");
    listbox.set_selection_mode(gtk::SelectionMode::Single);
    listbox.set_activate_on_single_click(true);
    listbox.set_can_focus(false);
    scroll.add(&listbox);
    outer.pack_start(&scroll, true, true, 0);

    let empty = gtk::Label::new(Some("Belum ada riwayat.\nSalin sesuatu dulu dengan Ctrl+C."));
    empty.set_justify(gtk::Justification::Center);
    empty.style_context().add_class("copas-empty");
    empty.set_no_show_all(true);
    outer.pack_start(&empty, true, true, 0);

    let hint = if paste.is_some() {
        "Enter atau klik: tempel   ·   Ctrl+P: sematkan   ·   Ctrl+D: hapus   ·   Esc"
    } else {
        "Enter atau klik: salin, lalu tekan Ctrl+V   ·   Ctrl+P: sematkan   ·   Ctrl+D: hapus"
    };
    let h = gtk::Label::new(Some(hint));
    h.set_xalign(0.0);
    h.set_line_wrap(true);
    h.style_context().add_class("copas-hint");
    outer.pack_end(&h, false, false, 0);
    outer.pack_end(&gtk::Separator::new(gtk::Orientation::Horizontal), false, false, 0);

    let p = Rc::new(Panel {
        app: app.clone(),
        win: win.clone(),
        search: search.clone(),
        listbox: listbox.clone(),
        scroll,
        empty,
        store: Store::new(cfg),
        items: RefCell::new(Vec::new()),
        closing: Cell::new(false),
        focused_once: Cell::new(false),
        prev_window,
        paste,
    });

    {
        let p2 = p.clone();
        listbox.set_filter_func(Some(Box::new(move |row| p2.matches(row))));
    }
    {
        let p2 = p.clone();
        search.connect_search_changed(move |_| {
            p2.listbox.invalidate_filter();
            p2.select_first(None);
        });
    }
    {
        let p2 = p.clone();
        search.connect_activate(move |_| p2.pick_selected());
    }
    {
        let p2 = p.clone();
        listbox.connect_row_activated(move |_, row| p2.pick(row.index()));
    }
    {
        let p2 = p.clone();
        clear_btn.connect_clicked(move |_| {
            p2.store.clear(true);
            p2.reload(None);
        });
    }
    {
        let p2 = p.clone();
        win.connect_key_press_event(move |_, ev| p2.on_key(ev));
    }
    {
        let p2 = p.clone();
        win.connect_focus_in_event(move |_, _| {
            p2.focused_once.set(true);
            glib::Propagation::Proceed
        });
    }
    {
        let p2 = p.clone();
        win.connect_focus_out_event(move |_, _| {
            // Tutup saat klik di luar panel (seperti Win+V).
            if p2.focused_once.get() && !p2.closing.get() {
                let p3 = p2.clone();
                glib::timeout_add_local_once(Duration::from_millis(150), move || {
                    if !p3.win.is_active() && !p3.closing.get() {
                        p3.app.quit();
                    }
                });
            }
            glib::Propagation::Proceed
        });
    }

    p.reload(None);
    win.show_all();
    win.present_with_time(gtk::current_event_time());
    search.grab_focus();
    if let Ok(ms) = env("COPAS_AUTOCLOSE_MS").parse::<u64>() {
        let a = app.clone();
        glib::timeout_add_local_once(Duration::from_millis(ms), move || a.quit());
    }
    p
}

impl Panel {
    fn item_at(&self, idx: i32) -> Option<Item> {
        if idx < 0 {
            return None;
        }
        self.items.borrow().get(idx as usize).cloned()
    }

    fn matches(&self, row: &gtk::ListBoxRow) -> bool {
        let q = self.search.text().trim().to_lowercase();
        if q.is_empty() {
            return true;
        }
        match self.item_at(row.index()) {
            Some(it) if it.is_image() => "gambar image".contains(&q),
            Some(it) => it.text().to_lowercase().contains(&q),
            None => false,
        }
    }

    fn visible_rows(&self) -> Vec<gtk::ListBoxRow> {
        self.listbox
            .children()
            .into_iter()
            .filter_map(|w| w.downcast::<gtk::ListBoxRow>().ok())
            .filter(|r| self.matches(r))
            .collect()
    }

    fn select_first(&self, keep_id: Option<String>) {
        let rows = self.visible_rows();
        let mut target = None;
        if let Some(id) = keep_id {
            target = rows.iter().find(|r| self.item_at(r.index()).map(|i| i.id == id).unwrap_or(false)).cloned();
        }
        if target.is_none() {
            target = rows.first().cloned();
        }
        match target {
            Some(r) => self.listbox.select_row(Some(&r)),
            None => self.listbox.unselect_all(),
        }
    }

    fn reload(self: &Rc<Self>, keep_id: Option<String>) {
        for c in self.listbox.children() {
            self.listbox.remove(&c);
        }
        let items = self.store.items();
        *self.items.borrow_mut() = items.clone();
        for it in &items {
            let row = self.make_row(it);
            self.listbox.add(&row);
        }
        self.listbox.show_all();
        let has = !items.is_empty();
        self.scroll.set_visible(has);
        self.empty.set_visible(!has);
        self.listbox.invalidate_filter();
        self.select_first(keep_id);
    }

    fn make_row(self: &Rc<Self>, item: &Item) -> gtk::ListBoxRow {
        let row = gtk::ListBoxRow::new();
        row.set_can_focus(false);
        let bx = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let content = gtk::Box::new(gtk::Orientation::Vertical, 3);
        let mut meta_txt;
        if item.is_image() {
            match gdk_pixbuf::Pixbuf::from_file_at_scale(item.image_path(), 340, 110, true) {
                Ok(pb) => {
                    let img = gtk::Image::from_pixbuf(Some(&pb));
                    img.set_halign(gtk::Align::Start);
                    content.pack_start(&img, false, false, 0);
                }
                Err(_) => {
                    let l = gtk::Label::new(Some("(gambar tidak bisa dibuka)"));
                    l.set_xalign(0.0);
                    content.pack_start(&l, false, false, 0);
                }
            }
            meta_txt = format!("Gambar · {} KB · {}", (item.size.unwrap_or(0) / 1024).max(1), human_time(item.ts));
        } else {
            let lbl = gtk::Label::new(Some(&preview_text(item.text(), 3, 280)));
            lbl.set_xalign(0.0);
            lbl.set_line_wrap(true);
            lbl.set_line_wrap_mode(pango::WrapMode::WordChar);
            lbl.set_lines(3);
            lbl.set_ellipsize(pango::EllipsizeMode::End);
            lbl.set_max_width_chars(46);
            content.pack_start(&lbl, false, false, 0);
            meta_txt = format!("{} · {} karakter", human_time(item.ts), item.text().chars().count());
        }
        if item.pinned {
            meta_txt = format!("Disematkan · {}", meta_txt);
        }
        let meta = gtk::Label::new(Some(&meta_txt));
        meta.set_xalign(0.0);
        meta.style_context().add_class("copas-meta");
        content.pack_start(&meta, false, false, 0);
        bx.pack_start(&content, true, true, 0);

        let btns = gtk::Box::new(gtk::Orientation::Vertical, 2);
        let pin = gtk::Button::with_label(if item.pinned { "★" } else { "☆" });
        pin.set_tooltip_text(Some(if item.pinned { "Lepas sematan" } else { "Sematkan (tidak ikut terhapus)" }));
        let del = gtk::Button::with_label("✕");
        del.set_tooltip_text(Some("Hapus dari riwayat"));
        for b in [&pin, &del] {
            b.set_relief(gtk::ReliefStyle::None);
            b.set_can_focus(false);
            b.style_context().add_class("copas-mini");
            btns.pack_start(b, false, false, 0);
        }
        let id = item.id.clone();
        let pinned = item.pinned;
        let p2 = self.clone();
        pin.connect_clicked(move |_| p2.toggle_pin(&id, pinned));
        let id = item.id.clone();
        let p2 = self.clone();
        del.connect_clicked(move |_| p2.delete(&id));
        bx.pack_end(&btns, false, false, 0);
        row.add(&bx);
        row
    }

    fn selected_item(&self) -> Option<Item> {
        self.listbox.selected_row().and_then(|r| self.item_at(r.index()))
    }

    fn toggle_pin(self: &Rc<Self>, id: &str, pinned: bool) {
        self.store.set_pinned(id, !pinned);
        self.reload(Some(id.to_string()));
    }

    fn delete(self: &Rc<Self>, id: &str) {
        let rows = self.visible_rows();
        let ids: Vec<String> = rows.iter().filter_map(|r| self.item_at(r.index()).map(|i| i.id)).collect();
        let mut next = None;
        if let Some(i) = ids.iter().position(|x| x == id) {
            if i + 1 < ids.len() {
                next = Some(ids[i + 1].clone());
            } else if i > 0 {
                next = Some(ids[i - 1].clone());
            }
        }
        self.store.remove(id);
        self.reload(next);
    }

    fn move_sel(&self, delta: i32) {
        let rows = self.visible_rows();
        if rows.is_empty() {
            return;
        }
        let cur = self.listbox.selected_row();
        let idx = cur.and_then(|c| rows.iter().position(|r| *r == c)).map(|i| i as i32).unwrap_or(-1);
        let idx = (idx + delta).clamp(0, rows.len() as i32 - 1) as usize;
        let row = &rows[idx];
        self.listbox.select_row(Some(row));
        let adj = self.scroll.vadjustment();
        let a = row.allocation();
        let (y, hgt) = (a.y() as f64, a.height() as f64);
        if y < adj.value() {
            adj.set_value(y);
        } else if y + hgt > adj.value() + adj.page_size() {
            adj.set_value(y + hgt - adj.page_size());
        }
    }

    fn on_key(self: &Rc<Self>, ev: &gdk::EventKey) -> glib::Propagation {
        use gdk::keys::constants as k;
        let key = ev.keyval();
        let st = ev.state();
        let ctrl = st.contains(gdk::ModifierType::CONTROL_MASK);
        let alt = st.contains(gdk::ModifierType::MOD1_MASK);
        let stop = glib::Propagation::Stop;
        if key == k::Escape {
            self.app.quit();
            return stop;
        }
        if key == k::Down || key == k::KP_Down || (ctrl && key == k::n) {
            self.move_sel(1);
            return stop;
        }
        if key == k::Up || key == k::KP_Up || (ctrl && key == k::k) {
            self.move_sel(-1);
            return stop;
        }
        if key == k::Page_Down {
            self.move_sel(5);
            return stop;
        }
        if key == k::Page_Up {
            self.move_sel(-5);
            return stop;
        }
        if key == k::Return || key == k::KP_Enter {
            self.pick_selected();
            return stop;
        }
        if ctrl && (key == k::p || key == k::P) {
            if let Some(it) = self.selected_item() {
                self.toggle_pin(&it.id, it.pinned);
            }
            return stop;
        }
        if (ctrl && (key == k::d || key == k::D)) || (key == k::Delete && self.search.text().is_empty()) {
            if let Some(it) = self.selected_item() {
                self.delete(&it.id);
            }
            return stop;
        }
        if alt {
            let digits = [k::_1, k::_2, k::_3, k::_4, k::_5, k::_6, k::_7, k::_8, k::_9];
            if let Some(i) = digits.iter().position(|d| *d == key) {
                let rows = self.visible_rows();
                if let Some(r) = rows.get(i) {
                    self.pick(r.index());
                }
                return stop;
            }
        }
        glib::Propagation::Proceed
    }

    fn pick_selected(self: &Rc<Self>) {
        let mut row = self.listbox.selected_row().filter(|r| self.matches(r));
        if row.is_none() {
            row = self.visible_rows().into_iter().next();
        }
        if let Some(r) = row {
            self.pick(r.index());
        }
    }

    fn pick(self: &Rc<Self>, idx: i32) {
        if self.closing.get() {
            return;
        }
        let item = match self.item_at(idx) {
            Some(i) => i,
            None => return,
        };
        self.closing.set(true);
        self.win.hide();
        // biarkan jendela benar-benar tertutup dan fokus kembali ke aplikasi sebelumnya
        let p = self.clone();
        glib::timeout_add_local_once(Duration::from_millis(60), move || p.finish_pick(item));
    }

    fn finish_pick(self: &Rc<Self>, item: Item) {
        if !copy_to_clipboard(&item) {
            self.gtk_fallback(&item);
            return;
        }
        if !item.pinned {
            self.store.touch(&item.id);
        }
        if let Some(m) = self.paste {
            std::thread::sleep(Duration::from_millis(self.store.cfg.paste_delay_ms));
            let term = m == PasteMethod::Xdotool
                && self.prev_window.as_deref().map(|w| is_terminal(&x11_window_class(w), &self.store.cfg)).unwrap_or(false);
            send_paste(m, self.prev_window.as_deref(), term);
        }
        self.app.quit();
    }

    /// Cadangan kalau wl-copy/xclip tidak ada: pakai clipboard GTK dan tetap hidup
    /// selama masih menjadi pemiliknya.
    fn gtk_fallback(self: &Rc<Self>, item: &Item) {
        let clip = gtk::Clipboard::get(&gdk::SELECTION_CLIPBOARD);
        if item.is_image() {
            match gdk_pixbuf::Pixbuf::from_file(item.image_path()) {
                Ok(pb) => clip.set_image(&pb),
                Err(_) => {
                    self.app.quit();
                    return;
                }
            }
        } else {
            clip.set_text(item.text());
        }
        clip.store();
        let guard = self.app.hold();
        let app = self.app.clone();
        let guard = Rc::new(RefCell::new(Some(guard)));
        let g2 = guard.clone();
        clip.connect_local("owner-change", false, move |_| {
            let a = app.clone();
            let g3 = g2.clone();
            glib::timeout_add_local_once(Duration::from_millis(500), move || {
                g3.borrow_mut().take();
                a.quit();
            });
            None
        });
        let app = self.app.clone();
        glib::timeout_add_seconds_local_once(3600, move || {
            guard.borrow_mut().take();
            app.quit();
        });
    }
}
