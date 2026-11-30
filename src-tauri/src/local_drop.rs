use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::net::UdpSocket;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use tauri::{AppHandle, Emitter};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::{broadcast, oneshot, Mutex};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SharedDropFile {
    pub id: String,
    pub name: String,
    pub path: String,
    pub size_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReceivedDropItem {
    pub id: String,
    pub kind: String,
    pub name: String,
    pub content_or_path: String,
    pub size_bytes: u64,
    pub timestamp: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LocalDropStatus {
    pub running: bool,
    pub url: String,
    pub port: u16,
    pub ip: String,
    pub connected_clients: usize,
    pub shared_files: Vec<SharedDropFile>,
    pub received_items: Vec<ReceivedDropItem>,
    pub save_dir: String,
}

pub struct LocalDropState {
    pub running: Mutex<bool>,
    pub port: Mutex<u16>,
    pub ip: Mutex<String>,
    pub connected_clients: AtomicUsize,
    pub shutdown_tx: Mutex<Option<oneshot::Sender<()>>>,
    pub shared_files: Mutex<Vec<SharedDropFile>>,
    pub received_items: Mutex<Vec<ReceivedDropItem>>,
    pub sse_tx: broadcast::Sender<String>,
}

impl LocalDropState {
    pub fn new() -> Self {
        let (sse_tx, _) = broadcast::channel(64);
        Self {
            running: Mutex::new(false),
            port: Mutex::new(0),
            ip: Mutex::new(detect_lan_ip()),
            connected_clients: AtomicUsize::new(0),
            shutdown_tx: Mutex::new(None),
            shared_files: Mutex::new(Vec::new()),
            received_items: Mutex::new(Vec::new()),
            sse_tx,
        }
    }
}

fn detect_lan_ip() -> String {
    let probes = [
        "8.8.8.8:80",
        "192.168.137.1:80",
        "192.168.1.1:80",
        "192.168.0.1:80",
        "10.0.0.1:80",
        "172.16.0.1:80",
    ];
    for target in probes {
        if let Ok(sock) = UdpSocket::bind("0.0.0.0:0") {
            if sock.connect(target).is_ok() {
                if let Ok(addr) = sock.local_addr() {
                    let ip = addr.ip();
                    if !ip.is_loopback() && !ip.to_string().starts_with("169.254.") {
                        return ip.to_string();
                    }
                }
            }
        }
    }
    "127.0.0.1".to_string()
}

fn drop_save_dir() -> PathBuf {
    let base = std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    let dir = base.join("Downloads").join("GraviDrop");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

fn sanitize_filename(raw: &str) -> String {
    let base_name = raw.rsplit(['/', '\\']).next().unwrap_or(raw);
    let cleaned: String = base_name
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' | '\0' => '_',
            _ if c.is_control() => '_',
            _ => c,
        })
        .collect();
    let trimmed = cleaned.trim().trim_matches('.');
    if trimmed.is_empty() {
        format!("file-{}", chrono::Utc::now().timestamp())
    } else {
        trimmed.to_string()
    }
}

fn unique_save_path(dir: &std::path::Path, safe_name: &str) -> (PathBuf, String) {
    let candidate = dir.join(safe_name);
    if !candidate.exists() {
        return (candidate, safe_name.to_string());
    }
    let path = std::path::Path::new(safe_name);
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("file");
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
    for idx in 1..=999 {
        let next_name = if ext.is_empty() {
            format!("{} ({})", stem, idx)
        } else {
            format!("{} ({}).{}", stem, idx, ext)
        };
        let next_path = dir.join(&next_name);
        if !next_path.exists() {
            return (next_path, next_name);
        }
    }
    let fallback = format!("{}-{}", chrono::Utc::now().timestamp_millis(), safe_name);
    (dir.join(&fallback), fallback)
}

fn mime_type_for_name(name: &str) -> &'static str {
    let ext = std::path::Path::new(name)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    match ext.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "svg" => "image/svg+xml",
        "mp4" => "video/mp4",
        "webm" => "video/webm",
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        "pdf" => "application/pdf",
        "txt" | "md" | "log" | "csv" => "text/plain; charset=utf-8",
        "json" => "application/json; charset=utf-8",
        "zip" => "application/zip",
        _ => "application/octet-stream",
    }
}

fn rfc5987_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 2);
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char);
            }
            _ => out.push_str(&format!("%{:02X}", b)),
        }
    }
    out
}

fn ascii_fallback_filename(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, ' ' | '.' | '-' | '_' | '(' | ')') {
                c
            } else {
                '_'
            }
        })
        .collect();
    if cleaned.trim().is_empty() {
        "download".to_string()
    } else {
        cleaned
    }
}

fn crc32(data: &[u8]) -> u32 {
    let mut crc: u32 = 0xFFFF_FFFF;
    for &b in data {
        crc ^= b as u32;
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

fn build_store_zip(entries: &[(String, Vec<u8>)]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut central = Vec::new();
    let mut used_names: HashMap<String, usize> = HashMap::new();
    let mut count: u16 = 0;

    for (raw_name, data) in entries {
        if count == u16::MAX {
            break;
        }
        let base = sanitize_filename(raw_name);
        let entry_name = match used_names.get_mut(&base) {
            Some(c) => {
                *c += 1;
                let p = std::path::Path::new(&base);
                let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or("file");
                let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("");
                if ext.is_empty() {
                    format!("{} ({})", stem, *c)
                } else {
                    format!("{} ({}).{}", stem, *c, ext)
                }
            }
            None => {
                used_names.insert(base.clone(), 0);
                base
            }
        };

        let name_bytes = entry_name.as_bytes();
        let crc = crc32(data);
        let size = data.len() as u32;
        let offset = out.len() as u32;

        // Local file header (UTF-8 flag 0x0800, method 0 = Store)
        out.extend_from_slice(&0x0403_4B50u32.to_le_bytes());
        out.extend_from_slice(&20u16.to_le_bytes());
        out.extend_from_slice(&0x0800u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(name_bytes);
        out.extend_from_slice(data);

        // Central directory header
        central.extend_from_slice(&0x0201_4B50u32.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&0x0800u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&crc.to_le_bytes());
        central.extend_from_slice(&size.to_le_bytes());
        central.extend_from_slice(&size.to_le_bytes());
        central.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u32.to_le_bytes());
        central.extend_from_slice(&offset.to_le_bytes());
        central.extend_from_slice(name_bytes);

        count += 1;
    }

    let cd_offset = out.len() as u32;
    let cd_size = central.len() as u32;
    out.extend_from_slice(&central);

    // End of central directory record
    out.extend_from_slice(&0x0605_4B50u32.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());

    out
}

fn url_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(hex) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                out.push(hex);
                i += 3;
                continue;
            }
        } else if bytes[i] == b'+' {
            out.push(b' ');
            i += 1;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}

fn mobile_web_ui(files: &[SharedDropFile]) -> String {
    let files_json = serde_json::to_string(files)
        .unwrap_or_else(|_| "[]".to_string())
        .replace("</", "<\\/");
    let tpl = r#"<!DOCTYPE html>
<html lang="id"><head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<title>Gravi Quick Share</title>
<style>
*{box-sizing:border-box}
html,body{margin:0;padding:0;background:#08090f;color:#f4f4f8;font-family:-apple-system,BlinkMacSystemFont,'Segoe UI',Roboto,sans-serif;overflow-x:hidden;-webkit-tap-highlight-color:transparent}
body{max-width:540px;margin:0 auto;padding:clamp(14px,4vw,22px)}
.hdr{display:flex;justify-content:space-between;align-items:center;gap:12px;margin-bottom:18px}
.brand{display:flex;align-items:center;gap:10px;min-width:0}
.logo{width:34px;height:34px;border-radius:10px;background:#161926;border:1px solid rgba(255,255,255,.12);display:flex;align-items:center;justify-content:center;font-weight:800;font-size:15px;color:#f4f4f8;flex-shrink:0}
h1{font-size:17px;line-height:1.2;margin:0;font-weight:700;letter-spacing:-.01em}
.sub{font-size:12px;color:#9ca3af;margin-top:2px}
.badge{font-size:11px;font-weight:600;padding:6px 11px;border-radius:999px;background:rgba(74,222,128,.14);color:#4ade80;border:1px solid rgba(74,222,128,.3);white-space:nowrap;flex-shrink:0}
.badge.off{background:rgba(251,191,36,.12);color:#fcd34d;border-color:rgba(251,191,36,.3)}
.card{background:#11131d;border:1px solid rgba(255,255,255,.08);border-radius:16px;padding:15px;margin-bottom:14px}
.sec-head{display:flex;justify-content:space-between;align-items:center;gap:10px;margin-bottom:10px;flex-wrap:wrap}
.sec-title{font-size:13px;font-weight:700;color:#f4f4f8}
.sec-hint{font-size:11.5px;color:#9ca3af}
.drop-zone{display:flex;flex-direction:column;align-items:center;justify-content:center;gap:6px;min-height:118px;padding:18px 14px;border-radius:14px;border:1.5px dashed rgba(56,189,248,.45);background:rgba(56,189,248,.06);text-align:center;cursor:pointer;transition:border-color .15s,background-color .15s}
.drop-zone.drag{border-color:#4ade80;background:rgba(74,222,128,.1)}
.drop-zone:focus-within{outline:2px solid #38bdf8;outline-offset:2px}
.drop-ico{width:38px;height:38px;border-radius:11px;background:#161e2e;color:#38bdf8;display:flex;align-items:center;justify-content:center;font-size:18px;font-weight:700}
.drop-main{font-size:14px;font-weight:700;color:#f4f4f8}
.drop-sub{font-size:12px;color:#9ca3af}
input[type=file]{position:absolute;width:1px;height:1px;opacity:0;overflow:hidden}
.prog-box{margin-top:12px;display:none}
.prog-meta{display:flex;justify-content:space-between;align-items:center;gap:8px;font-size:12px;margin-bottom:6px}
.prog-name{color:#e4e4e7;overflow:hidden;text-overflow:ellipsis;white-space:nowrap;min-width:0}
.prog-spd{color:#38bdf8;font-family:ui-monospace,SFMono-Regular,Menlo,monospace;font-size:11.5px;white-space:nowrap}
.prog-track{height:6px;border-radius:999px;background:rgba(255,255,255,.09);overflow:hidden}
.prog-fill{height:100%;width:0%;background:#4ade80;border-radius:999px;transition:width .1s linear}
.status{font-size:12.5px;margin-top:10px;min-height:18px;color:#4ade80;word-break:break-word}
.status.err{color:#fca5a5}
.tog{display:inline-flex;align-items:center;gap:7px;font-size:12px;color:#cbd5e1;min-height:36px;padding:4px 8px;border-radius:10px;background:rgba(255,255,255,.04);cursor:pointer}
.tog input{width:16px;height:16px;accent-color:#4ade80;cursor:pointer}
.file-list{display:flex;flex-direction:column;gap:8px}
.file-card{display:flex;align-items:center;justify-content:space-between;gap:10px;padding:10px 12px;border-radius:12px;background:rgba(255,255,255,.04);border:1px solid rgba(255,255,255,.06);min-width:0}
.file-info{display:flex;align-items:center;gap:10px;min-width:0;flex:1}
.ext-tag{font-size:10px;font-weight:700;font-family:ui-monospace,monospace;padding:5px 7px;border-radius:8px;background:#1a2030;color:#7dd3fc;flex-shrink:0;text-transform:uppercase}
.thumb{width:38px;height:38px;border-radius:8px;object-fit:cover;flex-shrink:0;background:#1a2030;border:1px solid rgba(255,255,255,.1)}
.dl-all{display:none;width:100%;min-height:44px;margin-bottom:10px;padding:10px 14px;border-radius:12px;background:rgba(56,189,248,.14);border:1px solid rgba(56,189,248,.35);color:#7dd3fc;font-size:13.5px;font-weight:700;text-decoration:none;align-items:center;justify-content:center}
.file-meta{min-width:0;flex:1}
.file-name{font-size:13.5px;font-weight:600;color:#f4f4f8;overflow:hidden;text-overflow:ellipsis;white-space:nowrap}
.file-size{font-size:11.5px;color:#9ca3af;font-family:ui-monospace,monospace;margin-top:2px}
.file-acts{display:flex;align-items:center;gap:6px;flex-shrink:0}
.act-btn{min-height:40px;padding:0 12px;border-radius:10px;border:1px solid rgba(255,255,255,.12);background:rgba(255,255,255,.06);color:#f4f4f8;font-size:12.5px;font-weight:600;text-decoration:none;display:inline-flex;align-items:center;justify-content:center;cursor:pointer}
.act-btn.primary{background:#38bdf8;border-color:#38bdf8;color:#08090f;font-weight:700}
.act-btn:focus-visible,.btn:focus-visible,textarea:focus-visible{outline:2px solid #38bdf8;outline-offset:2px}
.empty{font-size:12.5px;color:#9ca3af;padding:14px 8px;text-align:center;border-radius:12px;background:rgba(255,255,255,.02)}
textarea{width:100%;background:#08090f;color:#f4f4f8;border:1px solid rgba(255,255,255,.14);border-radius:12px;padding:12px;font-size:14px;font-family:inherit;resize:vertical;min-height:68px}
.btn{display:inline-flex;align-items:center;justify-content:center;width:100%;min-height:46px;padding:11px 16px;border-radius:12px;border:0;background:#38bdf8;color:#08090f;font-weight:700;font-size:14px;cursor:pointer;margin-top:10px}
.btn.sec{background:#4ade80;color:#062312}
.btn:disabled{opacity:.5;cursor:not-allowed}
</style></head><body>
<header class="hdr">
  <div class="brand">
    <div class="logo">G</div>
    <div>
      <h1>Gravi Quick Share</h1>
      <div class="sub">Transfer langsung lewat Wi-Fi lokal</div>
    </div>
  </div>
  <span class="badge" id="liveBadge">● Terhubung</span>
</header>

<main>
  <section class="card" aria-labelledby="sendTitle">
    <div class="sec-head">
      <div class="sec-title" id="sendTitle">Kirim ke Laptop</div>
      <div class="sec-hint">Langsung masuk ke Downloads/GraviDrop</div>
    </div>
    <label class="drop-zone" id="dropZone" for="fi">
      <div class="drop-ico">+</div>
      <div class="drop-main">Pilih Foto, Video, atau File</div>
      <div class="drop-sub">Tap di sini, langsung terkirim otomatis</div>
      <input type="file" id="fi" multiple>
    </label>
    <div class="prog-box" id="progWrap">
      <div class="prog-meta">
        <span class="prog-name" id="progName">Menyiapkan...</span>
        <span class="prog-spd" id="progSpeed">0%</span>
      </div>
      <div class="prog-track"><div class="prog-fill" id="progBar"></div></div>
    </div>
    <div class="status" id="st" role="status" aria-live="polite"></div>
  </section>

  <section class="card" aria-labelledby="recvTitle">
    <div class="sec-head">
      <div class="sec-title" id="recvTitle">Masuk dari Laptop</div>
      <label class="tog"><input type="checkbox" id="autoSave" checked> Auto-simpan</label>
    </div>
    <a class="dl-all" id="dlAllBtn" href="/download-all" download="GraviDrop-files.zip">Simpan Semua</a>
    <div class="file-list" id="fileList"></div>
    <div class="status" id="autoSt" style="color:#7dd3fc"></div>
  </section>

  <section class="card" aria-labelledby="txtTitle">
    <div class="sec-head">
      <div class="sec-title" id="txtTitle">Kirim Teks atau Link ke Laptop</div>
    </div>
    <textarea id="tx" placeholder="Tempel link atau catatan..."></textarea>
    <button type="button" class="btn sec" id="txBtn">Kirim Teks ke Gravi</button>
    <div class="status" id="txSt" role="status"></div>
  </section>
</main>

<script>
let files = __FILES_JSON__;

function escHtml(s) {
  return String(s).replace(/[&<>"']/g, (c) => ({
    '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;'
  }[c]));
}
function fmtSz(b) {
  if (b >= 1073741824) return (b / 1073741824).toFixed(2) + ' GB';
  if (b >= 1048576) return (b / 1048576).toFixed(1) + ' MB';
  return Math.max(1, Math.round(b / 1024)) + ' KB';
}
function fileExt(name) {
  const i = name.lastIndexOf('.');
  return i > 0 ? name.slice(i + 1, i + 5) : 'FILE';
}
function isImage(name) {
  return /\.(png|jpe?g|gif|webp)$/i.test(name);
}
function isPreviewable(name) {
  return /\.(png|jpe?g|gif|webp|svg|pdf|txt|md|json|mp4|webm|mp3)$/i.test(name);
}
function renderFiles() {
  const el = document.getElementById('fileList');
  const dlAllBtn = document.getElementById('dlAllBtn');
  if (dlAllBtn) {
    if (files.length > 1) {
      dlAllBtn.style.display = 'inline-flex';
      dlAllBtn.textContent = `Simpan Semua (${files.length} file, ZIP)`;
      dlAllBtn.href = `/download-all?v=${files.length}`;
    } else {
      dlAllBtn.style.display = 'none';
    }
  }
  if (!files.length) {
    el.innerHTML = '<div class="empty">Belum ada file dari laptop. Pilih atau tarik file di Gravi laptop agar muncul di sini.</div>';
    return;
  }
  el.innerHTML = files.map((f) => {
    const safeName = escHtml(f.name);
    const ext = escHtml(fileExt(f.name));
    const viewUrl = `/view/${encodeURIComponent(f.id)}`;
    const iconHtml = isImage(f.name)
      ? `<img class="thumb" src="${viewUrl}" width="38" height="38" alt="" loading="lazy">`
      : `<span class="ext-tag">${ext}</span>`;
    const viewBtn = isPreviewable(f.name)
      ? `<a class="act-btn" href="${viewUrl}" target="_blank" rel="noopener">Lihat</a>`
      : '';
    return `<div class="file-card">
      <div class="file-info">
        ${iconHtml}
        <div class="file-meta">
          <div class="file-name">${safeName}</div>
          <div class="file-size">${fmtSz(f.size_bytes)}</div>
        </div>
      </div>
      <div class="file-acts">
        ${viewBtn}
        <a class="act-btn primary" href="/download/${encodeURIComponent(f.id)}" download="${safeName}">Simpan</a>
      </div>
    </div>`;
  }).join('');
}
function triggerAutoSave(f) {
  const a = document.createElement('a');
  a.href = '/download/' + encodeURIComponent(f.id);
  a.download = f.name;
  document.body.appendChild(a);
  a.click();
  a.remove();
  document.getElementById('autoSt').textContent = 'Mengunduh otomatis ' + f.name + ' (tap Simpan jika diblokir browser).';
}
async function syncFiles() {
  try {
    const r = await fetch('/api/files', { cache: 'no-store' });
    if (r.ok) {
      files = await r.json();
      renderFiles();
    }
  } catch {}
}
renderFiles();

const ev = new EventSource('/events');
ev.onmessage = (e) => {
  try {
    const msg = JSON.parse(e.data);
    if (msg.type === 'new_file' && msg.file) {
      if (!files.some((x) => x.id === msg.file.id)) files.unshift(msg.file);
      renderFiles();
      if (document.getElementById('autoSave').checked) triggerAutoSave(msg.file);
    } else if (msg.type === 'remove_file') {
      files = files.filter((x) => x.id !== msg.id);
      renderFiles();
    }
  } catch {}
};
ev.onerror = () => {
  const b = document.getElementById('liveBadge');
  b.textContent = '○ Menyambung...';
  b.classList.add('off');
};
ev.onopen = () => {
  const b = document.getElementById('liveBadge');
  b.textContent = '● Terhubung';
  b.classList.remove('off');
  syncFiles();
};

function uploadOne(f, onProg) {
  return new Promise((resolve, reject) => {
    const t0 = performance.now();
    const xhr = new XMLHttpRequest();
    xhr.open('POST', '/upload?name=' + encodeURIComponent(f.name));
    xhr.upload.onprogress = (e) => {
      if (!e.lengthComputable) return;
      const dt = Math.max(0.05, (performance.now() - t0) / 1000);
      const mbps = (e.loaded / 1048576) / dt;
      onProg(Math.round((e.loaded / e.total) * 100), mbps);
    };
    xhr.onload = () => xhr.status === 200 ? resolve() : reject(new Error('HTTP ' + xhr.status));
    xhr.onerror = () => reject(new Error('Koneksi terputus'));
    xhr.send(f);
  });
}

let uploading = false;
async function uploadFileList(list) {
  if (uploading || !list || !list.length) return;
  uploading = true;
  const st = document.getElementById('st');
  const pw = document.getElementById('progWrap');
  const pb = document.getElementById('progBar');
  const pn = document.getElementById('progName');
  const ps = document.getElementById('progSpeed');
  st.classList.remove('err');
  pw.style.display = 'block';
  const total = list.length;
  try {
    for (let i = 0; i < total; i++) {
      const f = list[i];
      pb.style.width = '0%';
      pn.textContent = `(${i + 1}/${total}) ${f.name}`;
      ps.textContent = '0%';
      st.textContent = '';
      await uploadOne(f, (pct, mbps) => {
        pb.style.width = pct + '%';
        ps.textContent = `${pct}% · ${mbps.toFixed(1)} MB/s`;
      });
    }
    pb.style.width = '100%';
    ps.textContent = 'Selesai';
    st.textContent = `✓ ${total} file tersimpan ke Downloads/GraviDrop di laptop.`;
  } catch (err) {
    st.classList.add('err');
    st.textContent = 'Gagal mengirim: ' + (err && err.message ? err.message : 'coba lagi');
  } finally {
    document.getElementById('fi').value = '';
    uploading = false;
  }
}

document.getElementById('fi').addEventListener('change', (e) => uploadFileList(e.target.files));
const dz = document.getElementById('dropZone');
dz.addEventListener('dragover', (e) => { e.preventDefault(); dz.classList.add('drag'); });
dz.addEventListener('dragleave', () => dz.classList.remove('drag'));
dz.addEventListener('drop', (e) => {
  e.preventDefault();
  dz.classList.remove('drag');
  uploadFileList(e.dataTransfer.files);
});

async function sendText() {
  const tx = document.getElementById('tx');
  const st = document.getElementById('txSt');
  const btn = document.getElementById('txBtn');
  if (!tx.value.trim()) return;
  btn.disabled = true;
  st.classList.remove('err');
  try {
    const r = await fetch('/text', { method: 'POST', body: tx.value });
    if (!r.ok) throw new Error('HTTP ' + r.status);
    st.textContent = '✓ Teks terkirim ke Gravi.';
    tx.value = '';
  } catch {
    st.classList.add('err');
    st.textContent = 'Gagal mengirim teks.';
  } finally {
    btn.disabled = false;
  }
}
document.getElementById('txBtn').addEventListener('click', sendText);
document.getElementById('tx').addEventListener('keydown', (e) => {
  if ((e.ctrlKey || e.metaKey) && e.key === 'Enter') sendText();
});
</script></body></html>"#;
    tpl.replace("__FILES_JSON__", &files_json)
}

async fn handle_http_connection(
    mut stream: tokio::net::TcpStream,
    app: AppHandle,
    state: Arc<LocalDropState>,
) {
    let _ = stream.set_nodelay(true);
    let mut header_buf = Vec::with_capacity(4096);
    let mut temp = [0u8; 8192];
    let header_end;

    loop {
        let Ok(n) = stream.read(&mut temp).await else {
            return;
        };
        if n == 0 {
            return;
        }
        header_buf.extend_from_slice(&temp[..n]);
        if let Some(pos) = header_buf.windows(4).position(|w| w == b"\r\n\r\n") {
            header_end = pos + 4;
            break;
        }
        if header_buf.len() > 64 * 1024 {
            return;
        }
    }

    let head_str = String::from_utf8_lossy(&header_buf[..header_end]).to_string();
    let mut lines = head_str.lines();
    let first_line = lines.next().unwrap_or("");
    let parts: Vec<&str> = first_line.split_whitespace().collect();
    if parts.len() < 2 {
        return;
    }
    let method = parts[0];
    let target = parts[1];

    let mut headers: HashMap<String, String> = HashMap::new();
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            headers.insert(k.trim().to_lowercase(), v.trim().to_string());
        }
    }
    let has_content_length = headers.contains_key("content-length");
    let content_length: usize = headers
        .get("content-length")
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    let is_chunked = headers
        .get("transfer-encoding")
        .map(|s| s.to_ascii_lowercase().contains("chunked"))
        .unwrap_or(false);
    if headers
        .get("expect")
        .map(|s| s.to_ascii_lowercase().contains("100-continue"))
        .unwrap_or(false)
    {
        if stream.write_all(b"HTTP/1.1 100 Continue\r\n\r\n").await.is_err() {
            return;
        }
    }
    let leftover = &header_buf[header_end..];
    let path_only = target.split('?').next().unwrap_or(target);

    // SSE stream
    if method == "GET" && path_only == "/events" {
        let sse_hdr = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-cache\r\nConnection: keep-alive\r\nAccess-Control-Allow-Origin: *\r\n\r\n: connected\n\n";
        if stream.write_all(sse_hdr.as_bytes()).await.is_err() {
            return;
        }
        state.connected_clients.fetch_add(1, Ordering::Relaxed);
        let _ = app.emit("gravi:drop-clients", state.connected_clients.load(Ordering::Relaxed));

        let mut rx = state.sse_tx.subscribe();
        loop {
            tokio::select! {
                msg = rx.recv() => {
                    match msg {
                        Ok(data) => {
                            let frame = format!("data: {}\n\n", data);
                            if stream.write_all(frame.as_bytes()).await.is_err() {
                                break;
                            }
                        }
                        Err(broadcast::error::RecvError::Closed) => break,
                        Err(broadcast::error::RecvError::Lagged(_)) => continue,
                    }
                }
                _ = tokio::time::sleep(std::time::Duration::from_secs(15)) => {
                    if stream.write_all(b": ping\n\n").await.is_err() {
                        break;
                    }
                }
            }
        }
        state.connected_clients.fetch_sub(1, Ordering::Relaxed);
        let _ = app.emit("gravi:drop-clients", state.connected_clients.load(Ordering::Relaxed));
        return;
    }

    if method == "GET" && path_only == "/api/files" {
        let files = state.shared_files.lock().await.clone();
        let json = serde_json::to_string(&files).unwrap_or_else(|_| "[]".to_string());
        let resp = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json; charset=utf-8\r\nCache-Control: no-store\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            json.len(),
            json
        );
        let _ = stream.write_all(resp.as_bytes()).await;
    } else if method == "GET" && path_only == "/" {
        let files = state.shared_files.lock().await.clone();
        let html = mobile_web_ui(&files);
        let resp = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nCache-Control: no-store\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            html.len(),
            html
        );
        let _ = stream.write_all(resp.as_bytes()).await;
    } else if method == "GET" && path_only == "/download-all" {
        let files = state.shared_files.lock().await.clone();
        if files.is_empty() {
            let _ = stream
                .write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 8\r\nConnection: close\r\n\r\nNo Files")
                .await;
            return;
        }
        let zip_result = tokio::task::spawn_blocking(move || -> Result<Vec<u8>, &'static str> {
            const MAX_BATCH_BYTES: usize = 512 * 1024 * 1024;
            let mut entries = Vec::new();
            let mut total_bytes: usize = 0;
            for f in files {
                if let Ok(bytes) = std::fs::read(&f.path) {
                    total_bytes = total_bytes.saturating_add(bytes.len());
                    if total_bytes > MAX_BATCH_BYTES {
                        return Err("too_large");
                    }
                    entries.push((f.name, bytes));
                }
            }
            if entries.is_empty() {
                return Err("not_found");
            }
            Ok(build_store_zip(&entries))
        })
        .await;

        match zip_result {
            Ok(Ok(zip_bytes)) => {
                let header = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/zip\r\nContent-Disposition: attachment; filename=\"GraviDrop-files.zip\"\r\nCache-Control: no-store\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    zip_bytes.len()
                );
                if stream.write_all(header.as_bytes()).await.is_ok() {
                    let _ = stream.write_all(&zip_bytes).await;
                }
            }
            Ok(Err("too_large")) => {
                let _ = stream
                    .write_all(b"HTTP/1.1 413 Payload Too Large\r\nContent-Length: 9\r\nConnection: close\r\n\r\nToo Large")
                    .await;
            }
            _ => {
                let _ = stream
                    .write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 9\r\nConnection: close\r\n\r\nNot Found")
                    .await;
            }
        }
    } else if method == "GET" && (path_only.starts_with("/download/") || path_only.starts_with("/view/")) {
        let inline_mode = path_only.starts_with("/view/");
        let id = path_only
            .trim_start_matches("/download/")
            .trim_start_matches("/view/");
        let found = {
            let files = state.shared_files.lock().await;
            files.iter().find(|f| f.id == id).cloned()
        };
        if let Some(f) = found {
            if let Ok(mut file) = tokio::fs::File::open(&f.path).await {
                let len = file.metadata().await.map(|m| m.len()).unwrap_or(f.size_bytes);
                let mime = mime_type_for_name(&f.name);
                let disp = if inline_mode { "inline" } else { "attachment" };
                let ascii_name = ascii_fallback_filename(&f.name);
                let utf8_name = rfc5987_encode(&f.name);
                let header = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: {}\r\nContent-Disposition: {}; filename=\"{}\"; filename*=UTF-8''{}\r\nCache-Control: no-store\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    mime,
                    disp,
                    ascii_name,
                    utf8_name,
                    len
                );
                if stream.write_all(header.as_bytes()).await.is_ok() {
                    let mut buf = vec![0u8; 256 * 1024];
                    loop {
                        match file.read(&mut buf).await {
                            Ok(0) => break,
                            Ok(n) => {
                                if stream.write_all(&buf[..n]).await.is_err() {
                                    break;
                                }
                            }
                            Err(_) => break,
                        }
                    }
                }
                return;
            }
        }
        let _ = stream
            .write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 9\r\nConnection: close\r\n\r\nNot Found")
            .await;
    } else if method == "POST" && path_only == "/upload" {
        let raw_name = target
            .split("name=")
            .nth(1)
            .map(|s| s.split('&').next().unwrap_or(s))
            .map(url_decode)
            .unwrap_or_else(|| format!("upload-{}", chrono::Utc::now().timestamp()));
        let safe_name = sanitize_filename(&raw_name);
        let (save_path, final_name) = unique_save_path(&drop_save_dir(), &safe_name);

        if let Ok(mut out_file) = tokio::fs::File::create(&save_path).await {
            let mut written: usize = 0;
            if is_chunked {
                let mut chunk_buf = leftover.to_vec();
                let mut tmp = vec![0u8; 256 * 1024];
                loop {
                    while !chunk_buf.windows(2).any(|w| w == b"\r\n") {
                        match stream.read(&mut tmp).await {
                            Ok(0) | Err(_) => break,
                            Ok(n) => chunk_buf.extend_from_slice(&tmp[..n]),
                        }
                    }
                    let Some(line_pos) = chunk_buf.windows(2).position(|w| w == b"\r\n") else {
                        break;
                    };
                    let size_str = String::from_utf8_lossy(&chunk_buf[..line_pos]);
                    let size_hex = size_str.split(';').next().unwrap_or("").trim();
                    let Ok(chunk_size) = usize::from_str_radix(size_hex, 16) else {
                        break;
                    };
                    chunk_buf.drain(..line_pos + 2);
                    if chunk_size == 0 {
                        break;
                    }
                    while chunk_buf.len() < chunk_size + 2 {
                        match stream.read(&mut tmp).await {
                            Ok(0) | Err(_) => break,
                            Ok(n) => chunk_buf.extend_from_slice(&tmp[..n]),
                        }
                    }
                    let take = chunk_buf.len().min(chunk_size);
                    if take > 0 && out_file.write_all(&chunk_buf[..take]).await.is_ok() {
                        written += take;
                    }
                    let drain_end = (chunk_size + 2).min(chunk_buf.len());
                    chunk_buf.drain(..drain_end);
                }
            } else if has_content_length {
                if !leftover.is_empty() {
                    let to_write = leftover.len().min(content_length);
                    if out_file.write_all(&leftover[..to_write]).await.is_ok() {
                        written += to_write;
                    }
                }
                let mut buf = vec![0u8; 256 * 1024];
                while written < content_length {
                    let remain = content_length - written;
                    let max_read = remain.min(buf.len());
                    match stream.read(&mut buf[..max_read]).await {
                        Ok(0) => break,
                        Ok(n) => {
                            if out_file.write_all(&buf[..n]).await.is_err() {
                                break;
                            }
                            written += n;
                        }
                        Err(_) => break,
                    }
                }
            } else {
                if !leftover.is_empty() && out_file.write_all(leftover).await.is_ok() {
                    written += leftover.len();
                }
                let mut buf = vec![0u8; 256 * 1024];
                loop {
                    match stream.read(&mut buf).await {
                        Ok(0) => break,
                        Ok(n) => {
                            if out_file.write_all(&buf[..n]).await.is_err() {
                                break;
                            }
                            written += n;
                        }
                        Err(_) => break,
                    }
                }
            }
            let _ = out_file.flush().await;

            let item = ReceivedDropItem {
                id: Uuid::new_v4().to_string(),
                kind: "file".into(),
                name: final_name.clone(),
                content_or_path: save_path.to_string_lossy().to_string(),
                size_bytes: written as u64,
                timestamp: chrono::Utc::now().timestamp_millis(),
            };
            {
                let mut rec = state.received_items.lock().await;
                rec.insert(0, item.clone());
                rec.truncate(20);
            }
            let _ = app.emit("gravi:drop-received", &item);
            let resp_json = serde_json::json!({
                "ok": true,
                "name": final_name,
                "size_bytes": written
            })
            .to_string();
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                resp_json.len(),
                resp_json
            );
            let _ = stream.write_all(resp.as_bytes()).await;
        } else {
            let _ = stream
                .write_all(b"HTTP/1.1 500 Internal Server Error\r\nContent-Length: 5\r\nConnection: close\r\n\r\nError")
                .await;
        }
    } else if method == "POST" && path_only == "/text" {
        let mut body = leftover.to_vec();
        let mut buf = [0u8; 4096];
        let limit = if has_content_length {
            content_length.min(1024 * 1024)
        } else {
            1024 * 1024
        };
        while body.len() < limit {
            let Ok(n) = stream.read(&mut buf).await else { break };
            if n == 0 {
                break;
            }
            body.extend_from_slice(&buf[..n]);
        }
        if has_content_length {
            body.truncate(content_length);
        }
        let text = String::from_utf8_lossy(&body).trim().to_string();
        if !text.is_empty() {
            let item = ReceivedDropItem {
                id: Uuid::new_v4().to_string(),
                kind: "text".into(),
                name: "Teks dari HP".into(),
                content_or_path: text.clone(),
                size_bytes: text.len() as u64,
                timestamp: chrono::Utc::now().timestamp_millis(),
            };
            {
                let mut rec = state.received_items.lock().await;
                rec.insert(0, item.clone());
                rec.truncate(20);
            }
            let _ = app.emit("gravi:drop-received", &item);
        }
        let _ = stream
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nOK")
            .await;
    } else {
        let _ = stream
            .write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 9\r\nConnection: close\r\n\r\nNot Found")
            .await;
    }
}

async fn build_status(state: &LocalDropState) -> LocalDropStatus {
    let running = *state.running.lock().await;
    let port = *state.port.lock().await;
    let ip = state.ip.lock().await.clone();
    let connected_clients = state.connected_clients.load(Ordering::Relaxed);
    let shared_files = state.shared_files.lock().await.clone();
    let received_items = state.received_items.lock().await.clone();
    let url = if running && port > 0 {
        format!("http://{}:{}", ip, port)
    } else {
        String::new()
    };
    LocalDropStatus {
        running,
        url,
        port,
        ip,
        connected_clients,
        shared_files,
        received_items,
        save_dir: drop_save_dir().to_string_lossy().to_string(),
    }
}

async fn add_paths_to_drop(ld: &Arc<LocalDropState>, paths: Vec<String>) {
    let mut files = ld.shared_files.lock().await;
    for path in paths {
        let p = PathBuf::from(&path);
        let Ok(meta) = std::fs::metadata(&p) else {
            continue;
        };
        if !meta.is_file() {
            continue;
        }
        if files.iter().any(|f| f.path == path) {
            continue;
        }
        let name = p
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| path.clone());
        let item = SharedDropFile {
            id: Uuid::new_v4().to_string(),
            name,
            path,
            size_bytes: meta.len(),
        };
        if let Ok(evt) = serde_json::to_string(&serde_json::json!({
            "type": "new_file",
            "file": &item
        })) {
            let _ = ld.sse_tx.send(evt);
        }
        files.insert(0, item);
    }
}

#[tauri::command]
pub async fn get_local_drop_status(
    state: tauri::State<'_, crate::AppState>,
) -> Result<LocalDropStatus, String> {
    Ok(build_status(&state.local_drop).await)
}

#[tauri::command]
pub async fn start_local_drop(
    app: AppHandle,
    state: tauri::State<'_, crate::AppState>,
) -> Result<LocalDropStatus, String> {
    let ld = state.local_drop.clone();
    if *ld.running.lock().await {
        return Ok(build_status(&ld).await);
    }

    let listener = match TcpListener::bind("0.0.0.0:47899").await {
        Ok(l) => l,
        Err(_) => TcpListener::bind("0.0.0.0:0")
            .await
            .map_err(|e| format!("Gagal menyalakan server Local Drop: {}", e))?,
    };
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    let ip = detect_lan_ip();

    let (tx, mut rx) = oneshot::channel::<()>();
    {
        *ld.running.lock().await = true;
        *ld.port.lock().await = port;
        *ld.ip.lock().await = ip;
        *ld.shutdown_tx.lock().await = Some(tx);
    }

    let ld_loop = ld.clone();
    tauri::async_runtime::spawn(async move {
        loop {
            tokio::select! {
                _ = &mut rx => {
                    break;
                }
                accept_res = listener.accept() => {
                    if let Ok((stream, _)) = accept_res {
                        let app_c = app.clone();
                        let ld_c = ld_loop.clone();
                        tokio::spawn(async move {
                            handle_http_connection(stream, app_c, ld_c).await;
                        });
                    }
                }
            }
        }
        *ld_loop.running.lock().await = false;
        *ld_loop.port.lock().await = 0;
        ld_loop.connected_clients.store(0, Ordering::Relaxed);
    });

    Ok(build_status(&ld).await)
}

#[tauri::command]
pub async fn stop_local_drop(
    state: tauri::State<'_, crate::AppState>,
) -> Result<LocalDropStatus, String> {
    let ld = state.local_drop.clone();
    if let Some(tx) = ld.shutdown_tx.lock().await.take() {
        let _ = tx.send(());
    }
    *ld.running.lock().await = false;
    *ld.port.lock().await = 0;
    ld.connected_clients.store(0, Ordering::Relaxed);
    Ok(build_status(&ld).await)
}

#[tauri::command]
pub async fn add_local_drop_files(
    state: tauri::State<'_, crate::AppState>,
    paths: Vec<String>,
) -> Result<LocalDropStatus, String> {
    let ld = state.local_drop.clone();
    add_paths_to_drop(&ld, paths).await;
    Ok(build_status(&ld).await)
}

#[tauri::command]
pub async fn remove_local_drop_file(
    state: tauri::State<'_, crate::AppState>,
    id: String,
) -> Result<LocalDropStatus, String> {
    let ld = state.local_drop.clone();
    {
        let mut files = ld.shared_files.lock().await;
        files.retain(|f| f.id != id);
    }
    if let Ok(evt) = serde_json::to_string(&serde_json::json!({
        "type": "remove_file",
        "id": id
    })) {
        let _ = ld.sse_tx.send(evt);
    }
    Ok(build_status(&ld).await)
}

#[tauri::command]
pub async fn pick_local_drop_files(
    state: tauri::State<'_, crate::AppState>,
) -> Result<LocalDropStatus, String> {
    let ld = state.local_drop.clone();
    #[cfg(target_os = "windows")]
    let picked = tokio::task::spawn_blocking(|| -> Vec<String> {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x08000000;
        let ps = r#"
Add-Type -AssemblyName System.Windows.Forms
$dlg = New-Object System.Windows.Forms.OpenFileDialog
$dlg.Title = 'Pilih file untuk dibagikan ke HP lewat Gravi'
$dlg.Multiselect = $true
$dlg.Filter = 'Semua File (*.*)|*.*'
if ($dlg.ShowDialog() -eq [System.Windows.Forms.DialogResult]::OK) {
    $dlg.FileNames | ForEach-Object { Write-Output $_ }
}
"#;
        let Ok(out) = std::process::Command::new("powershell")
            .args(["-NoProfile", "-STA", "-Command", ps])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
        else {
            return Vec::new();
        };
        String::from_utf8_lossy(&out.stdout)
            .lines()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect()
    })
    .await
    .unwrap_or_default();

    #[cfg(not(target_os = "windows"))]
    let picked: Vec<String> = Vec::new();

    if !picked.is_empty() {
        add_paths_to_drop(&ld, picked).await;
    }
    Ok(build_status(&ld).await)
}

#[tauri::command]
pub fn open_drop_folder() -> Result<(), String> {
    let dir = drop_save_dir();
    #[cfg(target_os = "windows")]
    {
        let _ = std::process::Command::new("explorer")
            .arg(&dir)
            .spawn()
            .map_err(|e| format!("Gagal membuka folder: {}", e))?;
    }
    #[cfg(target_os = "linux")]
    {
        let _ = std::process::Command::new("xdg-open").arg(&dir).spawn();
    }
    Ok(())
}

#[tauri::command]
pub async fn open_drop_item(
    state: tauri::State<'_, crate::AppState>,
    path: String,
) -> Result<(), String> {
    let target = PathBuf::from(&path);
    if !target.exists() {
        return Err("File tidak ditemukan lagi di disk.".into());
    }
    let save_root = std::fs::canonicalize(drop_save_dir()).ok();
    let canon = std::fs::canonicalize(&target).map_err(|e| e.to_string())?;
    let in_drop_dir = save_root
        .as_ref()
        .map(|root| canon.starts_with(root))
        .unwrap_or(false);
    let known_received = state
        .local_drop
        .received_items
        .lock()
        .await
        .iter()
        .any(|x| x.kind == "file" && x.content_or_path == path);
    if !in_drop_dir && !known_received {
        return Err("Lokasi file di luar folder GraviDrop.".into());
    }

    #[cfg(target_os = "windows")]
    {
        let _ = std::process::Command::new("explorer")
            .arg(&canon)
            .spawn()
            .map_err(|e| format!("Gagal membuka file: {}", e))?;
    }
    #[cfg(target_os = "linux")]
    {
        let _ = std::process::Command::new("xdg-open").arg(&canon).spawn();
    }
    Ok(())
}

#[tauri::command]
pub fn reveal_drop_item(path: String) -> Result<(), String> {
    let target = PathBuf::from(&path);
    #[cfg(target_os = "windows")]
    {
        if target.exists() {
            let arg = format!("/select,{}", target.to_string_lossy());
            let _ = std::process::Command::new("explorer")
                .arg(arg)
                .spawn()
                .map_err(|e| format!("Gagal membuka Explorer: {}", e))?;
        } else {
            open_drop_folder()?;
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = target;
        open_drop_folder()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{
        build_store_zip, crc32, mime_type_for_name, rfc5987_encode, sanitize_filename,
        unique_save_path, url_decode,
    };

    #[test]
    fn sanitize_and_unique_paths_avoid_overwrites() {
        assert_eq!(sanitize_filename("../foo:bar?.png"), "foo_bar_.png");
        assert_eq!(url_decode("hello%20world+1.pdf"), "hello world 1.pdf");
        assert_eq!(mime_type_for_name("Photo.JPG"), "image/jpeg");
        assert_eq!(rfc5987_encode("foto liburan.png"), "foto%20liburan.png");

        let dir = std::env::temp_dir().join("gravi_drop_test_dir");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let (p1, n1) = unique_save_path(&dir, "note.txt");
        assert_eq!(n1, "note.txt");
        std::fs::write(&p1, b"1").unwrap();
        let (_p2, n2) = unique_save_path(&dir, "note.txt");
        assert_eq!(n2, "note (1).txt");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn crc32_and_store_zip_headers_are_valid() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        let zip = build_store_zip(&[
            ("a.txt".to_string(), b"hello".to_vec()),
            ("a.txt".to_string(), b"world!".to_vec()),
        ]);
        // Starts with PK\x03\x04 local header and ends with PK\x05\x06 EOCD
        assert!(zip.starts_with(b"PK\x03\x04"));
        assert!(zip.windows(4).any(|w| w == b"PK\x01\x02"));
        assert!(zip.windows(4).any(|w| w == b"PK\x05\x06"));
        // Deduplicated duplicate name in archive
        assert!(zip.windows(9).any(|w| w == b"a (1).txt"));
    }
}
