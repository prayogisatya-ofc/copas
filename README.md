# Copas: riwayat clipboard untuk Linux (Super+V)

Copas mencatat semua yang Anda salin (teks dan gambar). Tekan **Super+V** (tombol Windows + V) untuk membuka panel riwayat, pilih item, dan Copas menempelkannya ke jendela yang tadi aktif, seperti Win+V di Windows.

Copas ditulis dalam Rust dan sangat ringan: pencatatnya hanya memakai sekitar 3 MB RAM.

![Panel Copas](screenshot.png)

## Pasang

### Program siap pakai (disarankan)

Unduh dari [halaman Releases](https://github.com/prayogisatya-ofc/copas/releases/latest), lalu jalankan installer. Untuk PC 64-bit biasa (x86_64):

```bash
wget https://github.com/prayogisatya-ofc/copas/releases/latest/download/copas-linux-x86_64.tar.gz
tar xzf copas-linux-x86_64.tar.gz
cd copas-linux-x86_64
./install.sh
```

Untuk PC ARM 64-bit, ganti `x86_64` dengan `aarch64`. Program ini jalan di distro dengan glibc 2.31 ke atas: Zorin OS 16/17/18, Ubuntu 20.04 ke atas, Linux Mint 20 ke atas, Debian 11 ke atas, Fedora, dan Arch. Tidak perlu memasang Rust.

### Dari kode sumber

```bash
git clone https://github.com/prayogisatya-ofc/copas.git
cd copas
./install.sh
```

Tanpa folder `bin/`, installer mengompilasi Copas sendiri. Untuk itu perlu Rust, yang bisa dipasang dari [rustup.rs](https://rustup.rs). Paket lain untuk kompilasi (pkg-config dan GTK 3 untuk pengembang, misalnya `libgtk-3-dev` di Ubuntu, Zorin OS, dan Mint) dipasang otomatis oleh installer. Kompilasi pertama memakan beberapa menit.

Installer akan:

1. Memasang paket yang dibutuhkan (meminta sandi sudo): `xclip`, `xdotool`, `xprop`, `wl-clipboard`, dan GTK 3 kalau belum ada.
2. Memasang `copas` (panel) dan `copasd` (pencatat) ke `~/.local/bin/`.
3. Menjalankan `copasd` otomatis setiap kali Anda login.
4. Memasang shortcut **Super+V** di GNOME (termasuk Zorin OS), Ubuntu, Pop!_OS, Budgie, Cinnamon, XFCE (termasuk Zorin OS Lite), dan MATE. Di GNOME, Super+V aslinya membuka daftar notifikasi; installer memindahkannya (Super+M tetap membuka notifikasi), dan uninstall mengembalikannya.

Pilihan lain: `--no-deps`, `--no-shortcut`, `--key '<Super><Shift>v'`, dan `--build` untuk mengompilasi sendiri (butuh Rust dari rustup.rs dan `libgtk-3-dev`). Installer mengompilasi sendiri secara otomatis kalau folder `bin/` kosong atau program di dalamnya tidak cocok, misalnya di PC ARM.

## Cara pakai

| Tombol | Fungsi |
|---|---|
| Super+V | buka panel (tekan lagi untuk menutup) |
| ketik langsung | cari di riwayat |
| ↑ / ↓, Enter, atau klik | pilih dan tempel |
| Alt+1 … Alt+9 | tempel item ke-1 sampai ke-9 |
| Ctrl+P atau ☆ | sematkan; item yang disematkan tidak ikut terhapus |
| Ctrl+D, Delete, atau ✕ | hapus item |
| Esc atau klik di luar | tutup panel |

Perintah terminal: `copas list`, `copas clear` (`--all` juga menghapus yang disematkan), `copas status`.

## Seberapa ringan

Diukur di layar X11 virtual dengan 100 item di riwayat:

| | Hasil |
|---|---|
| RAM pencatat yang selalu jalan | 2,7 MB (0,4 MB milik sendiri) |
| CPU pencatat saat diam | 0% |
| CPU untuk 20 kali salin | 0,02 detik |
| Waktu buka panel | sekitar 0,17 detik |
| RAM panel saat terbuka | 33 MB |

Panel hanya hidup selama terbuka, jadi yang selalu memakai RAM hanyalah `copasd`.

## Dukungan desktop

| Sesi | Mencatat riwayat | Tempel otomatis |
|---|---|---|
| X11 (Zorin "on Xorg", Mint, XFCE, MATE, Cinnamon, dll.) | ya | ya (xdotool; di terminal memakai Ctrl+Shift+V) |
| GNOME Wayland (Zorin, Ubuntu, Fedora) | ya, lewat XWayland | tidak; item disalin, lalu tekan Ctrl+V sendiri |
| KDE Plasma Wayland | ya (wl-paste) | tidak bawaan; bisa dengan ydotool |
| Sway, Hyprland, wlroots lain | ya (wl-paste) | ya kalau `wtype` terpasang |

Cek jenis sesi Anda dengan `echo $XDG_SESSION_TYPE`. Di Zorin OS, sesi X11 bisa dipilih lewat ikon roda di layar login.

Wayland sengaja melarang aplikasi menekan tombol di jendela lain, jadi di GNOME dan KDE Wayland panel hanya menyalin item yang dipilih. Kalau ingin tempel otomatis juga di sana, pasang `ydotool` dan jalankan `ydotoold` (butuh akses `/dev/uinput`).

Di KDE Plasma, Meta+V sudah dipakai Klipper. Hapus dulu shortcut Klipper itu, lalu tambahkan shortcut baru dengan perintah `~/.local/bin/copas show` di System Settings > Keyboard > Shortcuts. Untuk Sway/Hyprland/i3, installer mencetak baris konfigurasinya.

## Pengaturan

Buat `~/.config/copas/config.json` bila perlu, contohnya:

```json
{ "max_items": 200, "auto_paste": false, "save_images": true }
```

| Kunci | Bawaan | Arti |
|---|---|---|
| `max_items` | 100 | jumlah item (selain yang disematkan) yang disimpan |
| `auto_paste` | true | langsung tempel setelah memilih |
| `paste_delay_ms` | 180 | jeda sebelum Ctrl+V; naikkan kalau tempel kadang gagal |
| `save_images` | true | simpan juga gambar |
| `skip_sensitive` | true | jangan catat sandi dari KeePassXC dan pengelola sandi lain yang menandai salinannya |
| `terminal_classes` | daftar | jendela yang ditempel dengan Ctrl+Shift+V |

Riwayat disimpan di `~/.local/share/copas/` dengan izin hanya untuk Anda (0600). Isinya teks biasa, jadi hapus item sensitif dengan Ctrl+D.

## Hapus

```bash
./uninstall.sh           # program, autostart, dan shortcut
./uninstall.sh --purge   # juga riwayat dan pengaturan
```

## Jika ada masalah

- `copas status` menunjukkan apakah pencatat berjalan, backend yang dipakai, dan alat tempel otomatis.
- Log ada di `~/.cache/copas/daemon.log`. Jalankan `COPAS_DEBUG=1 copasd daemon` di terminal untuk melihat log langsung.
- Panel tidak muncul dengan Super+V: logout lalu login lagi, atau cek shortcut di pengaturan keyboard (perintah `~/.local/bin/copas show`).
- Menyalin file dari pengelola file tercatat sebagai teks berisi lokasi file, bukan file-nya.

## Kode sumber

Kode ada di `core/` (riwayat dan alat bersama), `copasd/` (pencatat, memakai x11rb tanpa GTK), dan `copas/` (panel GTK 3). Kompilasi dan uji:

```bash
cargo build --release
cargo test -p copas_core
```

## Rilis baru

Naikkan `version` di `Cargo.toml`, lalu buat dan push tag versinya:

```bash
git tag v1.0.1
git push origin v1.0.1
```

GitHub Actions akan mengompilasi Copas untuk x86_64 dan aarch64 lalu memasang hasilnya di halaman Releases.
