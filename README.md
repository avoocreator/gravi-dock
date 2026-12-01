<div align="center">
  <img src="src-tauri/icons/icon.png" alt="Logo maskot Gravi" width="112" height="112" />
  <h1>Gravi</h1>
  <p>
    Dock interaktif bergaya Dynamic Island untuk Windows 10 dan Windows 11, dibangun dengan Tauri 2, Rust, React, TypeScript, dan maskot robot-kucing 60 fps di Canvas 2D.
  </p>

  <p>
    <img src="https://img.shields.io/badge/version-0.2.0-11131b?style=flat-square&labelColor=242436" alt="Versi 0.2.0" />
    <img src="https://img.shields.io/badge/platform-Windows%2010%20%7C%2011%20(x64)-0078D4?style=flat-square&logo=windows&logoColor=white" alt="Windows 10 dan 11 x64" />
    <img src="https://img.shields.io/badge/license-MIT-16a34a?style=flat-square" alt="Lisensi MIT" />
  </p>
</div>

---

## Mengenal Gravi

Gravi duduk di tepi atas layar dalam bentuk pill ringkas yang tembus klik saat tidak disentuh kursor. Saat kursor mendekat, notifikasi masuk, atau file diseret ke arah dock, pill otomatis melebar menjadi panel kerja dengan 7 modul utama (`AI`, `GitHub`, `Kalender`, `Drop`, `Musik`, `Sistem`, dan `Fokus`) ditambah jendela `Pengaturan` terpisah.

Semua proses berat berjalan di backend Rust (`gravi.exe`), sementara komunikasi dengan agen AI CLI ditangani helper ringan fail-open bernama `gravi-hook.exe`.

---

## Aset & Review Maskot (`GraviCanvas`)

Maskot Gravi tidak memakai GIF statis. Seluruh karakter dirender secara prosedural pada **Canvas 2D (60 fps)** di [GraviCanvas.tsx](src/components/GraviCanvas.tsx) dengan kurva bezier dan gradien dinamis yang bereaksi terhadap pergerakan kursor serta event sistem Windows.

<div align="center">
  <img src="docs/assets/gravi-mascot-showcase.png" alt="Sheet ekspresi maskot Gravi yang dirender langsung dari geometri Canvas 2D" width="100%" />
</div>

### Anatomi Visual & Perilaku

| Komponen | Detail Desain & Implementasi |
| --- | --- |
| **Helm & Visor** | Cangkang putih (`#FFFFFF` ke `#DBD5F3`) dengan visor kaca gelap (`#242436` ke `#13131F`) dan kilau specular di sudut kiri atas. |
| **Telinga LED Adaptif** | Telinga kiri memakai gradien biru-cyan-mint dan telinga kanan oranye-kuning saat siaga. Warnanya otomatis berubah menjadi hijau saat `charging` / `pomo_break`, kuning-amber saat `pomo_focus`, atau merah berkedip saat `panic` / `low_battery`. |
| **Eye Tracking & Kedip** | Mata LED mengikuti posisi kursor global (dikirim tiap 25 ms melalui event `gravi:cursor-pos`) dengan interpolasi halus dan timer kedip acak tiap 2 hingga 5 detik. |
| **Interaksi Langsung** | Klik 1x untuk berganti ekspresi, klik cepat berturut-turut untuk memicu efek `squish` / `dizzy`, gerakkan kursor bolak-balik di atas maskot untuk mode `love` / `shy`, atau seret file ke island untuk mengubah maskot menjadi kotak penerima (`drop`). |
| **Katalog Mood** | Total **27 mood** (`idle`, `happy`, `love`, `wink`, `sleepy`, `excited`, `thinking`, `surprised`, `cool`, `shy`, `squish`, `dizzy`, `alert`, `dancing`, `focus`, `drop`, `charging`, `low_battery`, `battery_full`, `wifi`, `wifi_off`, `capslock`, `celebrate`, `notif`, `panic`, `pomo_break`, `pomo_focus`). |

---

## Fitur Utama

| Modul | Kemampuan Teknis |
| --- | --- |
| **AI Monitor & CLI Hook** | Memantau proses AI desktop (`Claude`, `Gemini`, `ChatGPT`, `Antigravity`, `Hermes`, `OpenBot`) dan CLI (`antigravity-cli`, `copilot-cli`) beserta pembacaan tail transkrip untuk status `active`, `waiting`, dan `idle`. Helper `gravi-hook.exe` terhubung ke IPC localhost `127.0.0.1:47891` untuk menampilkan kartu persetujuan `Allow / Always / Deny` dan feed aktivitas CLI. |
| **LocalDrop (HP ↔ Laptop)** | Server HTTP + SSE LAN lokal (`0.0.0.0:47899`) untuk transfer file dan teks dua arah tanpa internet. Cukup scan QR dari HP untuk membuka UI web mobile yang mendukung auto-upload berkecepatan real-time, preview thumbnail gambar, unduh satuan (`/download/<id>`), dan unduh massal sekali ketuk sebagai arsip ZIP Store (`/download-all`). File masuk tersimpan langsung di `Downloads/GraviDrop`. |
| **Media & Mixer Audio** | Sinkronisasi pemutar musik lewat Windows GSMTC (judul, artis, album, artwork base64, progress bar interaktif, fallback `playerctl` di Linux) dan mixer volume/mute per aplikasi via Windows WASAPI (`IAudioSessionManager2`). |
| **Notifikasi & Quick Reply** | Membaca toast Windows lewat `UserNotificationListener` dengan filter aplikasi chat (WhatsApp, Telegram, Discord, Slack, Messenger, Teams, LINE, dan push web browser), pengelompokan popup anti-spam, serta balas cepat ke jendela/tab chat aktif via Windows UI Automation. |
| **Pomodoro & Focus Habit** | Timer berbasis wall-clock (`pomoEndsAt`) agar tetap akurat meski tab ditutup, transisi otomatis Fokus dan Istirahat, nada synth Web Audio + ekspresi khusus, serta checklist target harian di `localStorage` dengan alarm jam batas. |
| **GitHub & Kalender** | Mengambil kalender kontribusi GitHub GraphQL (3, 6, atau 12 bulan), daftar repo aktif, dan commit pengguna (bot difilter). Panel Kalender mendukung Google Calendar OAuth API v3 maupun Secret iCal URL (`.ics`), pengingat sebelum rapat, serta asisten AI jadwal (Ollama, LM Studio, OpenAI, Anthropic, Gemini, GitHub Models, Claude CLI, atau Gemini CLI). |
| **System HUD & Hardware** | HUD otomatis untuk Caps Lock, status pengisian & baterai lemah, pergantian SSID Wi-Fi, dan baterai perangkat Bluetooth. Tab Sistem menampilkan grafik CPU, RAM, GPU/VRAM (`nvidia-smi`), daftar 5 proses teratas, perangkat Bluetooth, kecepatan jaringan + ping TCP, serta QR Share untuk Wi-Fi aktif. |

---

## Tech Stack & Arsitektur Teknis

<p>
  <img src="https://img.shields.io/badge/Tauri%202-24C8D8?style=for-the-badge&logo=tauri&logoColor=09090d" alt="Tauri 2" />
  <img src="https://img.shields.io/badge/Rust-000000?style=for-the-badge&logo=rust&logoColor=white" alt="Rust" />
  <img src="https://img.shields.io/badge/React%2018-20232A?style=for-the-badge&logo=react&logoColor=61DAFB" alt="React 18" />
  <img src="https://img.shields.io/badge/TypeScript-3178C6?style=for-the-badge&logo=typescript&logoColor=white" alt="TypeScript" />
  <img src="https://img.shields.io/badge/Tailwind%20CSS-0F172A?style=for-the-badge&logo=tailwindcss&logoColor=38BDF8" alt="Tailwind CSS" />
  <img src="https://img.shields.io/badge/Vite%206-1B1B2F?style=for-the-badge&logo=vite&logoColor=FFD62E" alt="Vite 6" />
  <img src="https://img.shields.io/badge/Zustand%205-443E38?style=for-the-badge&logo=react&logoColor=white" alt="Zustand 5" />
  <img src="https://img.shields.io/badge/Windows%20Win32%20%2F%20WinRT-0078D4?style=for-the-badge&logo=windows&logoColor=white" alt="Windows API" />
  <img src="https://img.shields.io/badge/GitHub%20Actions-2088FF?style=for-the-badge&logo=githubactions&logoColor=white" alt="GitHub Actions" />
</p>

| Lapisan | Teknologi / Crate | Peran di Sistem |
| --- | --- | --- |
| **Shell & Window** | `tauri` v2, `tauri-plugin-global-shortcut`, `tauri-plugin-single-instance`, `tauri-plugin-opener` | Jendela transparan `alwaysOnTop`, sinkronisasi hit-box klik-tembus (`update_hit_rect` + `set_ignore_cursor_events`), system tray, dan pintasan global. |
| **Async & Jaringan** | `tokio` (`full`), `reqwest` v0.12 (`rustls-tls`), `uuid`, `chrono` | Event loop background watcher, server TCP IPC (`47891`), server HTTP/SSE LocalDrop (`47899`), arsip ZIP Store tanpa kompresi eksternal, dan pemanggil API GitHub/Kalender/AI. |
| **Integrasi OS Windows** | `windows` v0.58 (`Win32_Media_Audio`, `Media_Control`, `UI_Notifications`, `Win32_System_Power`, `Win32_UI_*`), `sysinfo` v0.33 | Kontrol media GSMTC, mixer WASAPI, listener toast Windows, status baterai/Caps Lock, statistik CPU/RAM/proses, serta query UIAutomation/PowerShell/netsh. |
| **Penyimpanan Rahasia** | `keyring` v3 (`windows-native`, `crypto-rust`) | Menyimpan token sensitif (GitHub PAT, iCal/OAuth Google, API key AI) di OS Credential Manager (`app.gravi`), bukan file teks biasa. |
| **Frontend UI** | `react` 18.3, `zustand` 5, `tailwindcss` 3.4, `lucide-react`, Canvas 2D, Web Audio API | State reaktif antartab, layout Dynamic Island dengan transisi spring CSS, generator matriks QR internal (`qrGenerator.ts`), dan efek suara synth lokal (`soundEffects.ts`). |
| **Hook CLI Relay** | `hook-cli` (`gravi-hook.exe`, Rust + `serde_json`) | Binary terpisah berketergantungan minimal yang membaca stdin JSON tool CLI dan meneruskannya ke Gravi dengan perilaku fail-open. |

### Alur Kerja Ringkas

```text
[AI CLI / Agent] --stdin JSON--> [gravi-hook.exe] --TCP 127.0.0.1:47891--> [ipc_server.rs] --> Tauri Event --> [IslandShell / AgentPill]
[Browser HP]     <--HTTP + SSE LAN 0.0.0.0:47899--------------------------> [local_drop.rs] <--> ~/Downloads/GraviDrop
[Windows OS]     <--WASAPI / GSMTC / Toast / Power / sysinfo--------------> [Watchers Rust] --> State Store (Zustand) --> UI + GraviCanvas
```

---

## Instalasi & Cara Penggunaan

### 1. Instalasi di Windows

1. Unduh installer `Gravi_0.2.0_x64-setup.exe` dari halaman [Releases](https://github.com/avoocreator/gravi-dock/releases/latest).
2. Jalankan file installer. Gravi memasang aplikasi di mode `currentUser`, jadi tidak meminta hak Administrator.
3. Bila Windows Defender SmartScreen muncul karena installer belum memakai sertifikat code-signing berbayar, klik **More info** lalu **Run anyway**.

> **Prasyarat sistem:** Windows 10 atau Windows 11 (64-bit) dengan Microsoft Edge WebView2 Runtime (sudah bawaan Windows 11).

### 2. Pengaturan Awal

Buka tab **Pengaturan** lewat ikon gerigi di kanan atas panel expanded atau klik kanan ikon **Gravi** di System Tray:

- **Kredensial API & Token:** Masukkan GitHub PAT (`read:user`, `repo`), Google Calendar Secret iCal URL atau OAuth token, serta API key OpenAI/Anthropic/Gemini di bagian masing-masing. Semua kunci tersimpan di Windows Credential Manager.
- **Izin Notifikasi Windows:** Masuk ke bagian **HUD & Notifikasi**, lalu gunakan tombol pintas ke Windows Settings untuk mengaktifkan **Notification access** agar notifikasi chat bisa dibaca dan dibalas langsung.
- **CLI Hook (Opsional):** Di bagian **AI Monitor & Hooks**, salin command dan path `gravi-hook.exe` yang sudah dibundel untuk dipasang ke konfigurasi hook AI CLI.

### 3. Cara Pakai Harian

- **Navigasi & Pintasan:** Arahkan kursor ke pill di atas layar (atau tekan `Alt + Space`) untuk membuka/menutup dock. Tekan `Alt + C` untuk langsung melompat ke panel **LocalDrop** (kedua shortcut bisa diubah di Pengaturan).
- **Transfer File HP ↔ Laptop (LocalDrop):**
  - *Laptop ke HP:* Seret file langsung ke pill Gravi di layar atau klik `+ Pilih File` di tab **Drop**, lalu scan QR dari kamera/browser HP dan tekan `Simpan` atau `Simpan Semua (ZIP)`.
  - *HP ke Laptop:* Dari halaman QR di HP, pilih foto/video/dokumen atau ketik teks lalu kirim; file otomatis masuk ke `Downloads/GraviDrop` dan muncul di daftar dock dengan tombol `Buka` dan `Explorer`.
  - Izinkan akses Private/Local Network saat Windows Firewall menanyakannya pertama kali.
- **Balas Cepat Chat:** Saat notifikasi WhatsApp/Telegram/Discord muncul di dock, ketik balasan langsung di kolom input lalu tekan Enter. Gravi akan memfokuskan jendela atau tab browser chat terkait dan mengirim pesannya.
- **Pomodoro & Target Harian:** Atur durasi fokus/istirahat di Pengaturan, aktifkan `Auto-lanjut` jika ingin sesi langsung berganti, lalu isi checklist **Focus Habit Hari Ini** beserta jam batasnya di tab **Fokus**.

---

## Build & Pengembangan Lokal

### Prasyarat Developer

- Node.js 20+
- Rust dan Cargo (`rustup`)
- Microsoft C++ Build Tools (Desktop development with C++) dan WebView2 Runtime
- Target toolchain Windows (`x86_64-pc-windows-msvc` atau GNU/WinLibs)

### Perintah

```powershell
# 1. Masuk ke folder proyek dan pasang dependensi frontend
cd gravi-dock
npm install

# 2. Jalankan mode development (Vite + Tauri)
npm run tauri dev

# 3. Cek build TypeScript & Rust tanpa memaketkan installer
npm run build
cargo check --manifest-path src-tauri\Cargo.toml

# 4. Build rilis lengkap + installer NSIS (.exe)
npm run pack
```

Perintah `npm run pack` akan mem-build `hook-cli/target/release/gravi-hook.exe` (via `scripts/prepare-hook.mjs`), menyalinnya ke `src-tauri/resources/`, mem-build bundle frontend `dist/`, lalu mengemas binary release menjadi `src-tauri/target/release/bundle/nsis/Gravi_<versi>_x64-setup.exe`.

### Rilis Otomatis (GitHub Actions)

Workflow di [.github/workflows/release.yml](.github/workflows/release.yml) mem-build dan mengunggah installer NSIS secara otomatis ke GitHub Releases saat tag versi (`v*`) di-push:

```powershell
git push origin main
git tag v0.2.0
git push origin v0.2.0
```

Pastikan versi di [package.json](package.json), [package-lock.json](package-lock.json), [src-tauri/tauri.conf.json](src-tauri/tauri.conf.json), [src-tauri/Cargo.toml](src-tauri/Cargo.toml), dan [hook-cli/Cargo.toml](hook-cli/Cargo.toml) sudah cocok sebelum membuat tag.

---

## Struktur Proyek

```text
gravi-dock/
├── .github/workflows/release.yml   # Build & publish installer Windows NSIS via tag v*
├── docs/assets/                    # Aset dokumentasi (expression sheet maskot)
├── hook-cli/                       # Helper CLI fail-open (gravi-hook.exe)
├── scripts/prepare-hook.mjs        # Build & salin hook-cli ke resources Tauri
├── src/                            # Frontend React + TypeScript + Zustand + Canvas 2D
│   ├── components/
│   │   ├── GraviCanvas.tsx         # Renderer maskot robot-kucing 60 fps
│   │   ├── IslandShell.tsx         # Shell pill, HUD, quick reply, hit-rect sync
│   │   ├── SettingsWindow.tsx      # Jendela pengaturan terpisah
│   │   └── pills/                  # Panel modul (Agent, GitHub, Calendar, Drop, Music, System, Pomodoro)
│   ├── lib/                        # Tauri invoke bridge, generator QR, Web Audio synth
│   └── store/useIslandStore.ts     # State global aplikasi
└── src-tauri/                      # Backend Rust Tauri 2
    ├── capabilities/default.json   # Izin window & plugin Tauri
    ├── icons/                      # Ikon aplikasi & maskot (PNG/ICO)
    └── src/                        # Modul OS (IPC, LocalDrop, GSMTC/WASAPI, UIA reply, Keyring, Watchers)
```

---

## Lisensi

Proyek ini dirilis dengan lisensi MIT. Lihat [LICENSE](LICENSE).
