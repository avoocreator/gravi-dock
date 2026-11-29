use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use tauri::{AppHandle, Emitter};
use tokio::time::{sleep, Duration};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OsNotificationItem {
    pub id: String,
    pub app_name: String,
    pub title: String,
    pub body: String,
    pub is_messaging: bool,
    pub can_reply: bool,
    pub timestamp: i64,
}

const DESKTOP_MESSAGING_APPS: &[(&str, &str)] = &[
    ("whatsapp", "WhatsApp"),
    ("telegram", "Telegram"),
    ("discord", "Discord"),
    ("slack", "Slack"),
    ("messenger", "Messenger"),
    ("instagram", "Instagram"),
    ("microsoft teams", "Teams"),
    ("msteams", "Teams"),
    ("ms-teams", "Teams"),
    ("signal", "Signal"),
    ("wechat", "WeChat"),
    ("weixin", "WeChat"),
    ("viber", "Viber"),
    ("kakaotalk", "KakaoTalk"),
    ("beeper", "Beeper"),
    ("skype", "Skype"),
    ("line", "LINE"),
];

const BROWSER_MESSAGING_ORIGINS: &[(&str, &str)] = &[
    ("web.whatsapp.com", "WhatsApp"),
    ("web.telegram.org", "Telegram"),
    ("discord.com", "Discord"),
    ("app.slack.com", "Slack"),
    ("messenger.com", "Messenger"),
    ("instagram.com", "Instagram"),
    ("teams.microsoft.com", "Teams"),
    ("teams.live.com", "Teams"),
];

const BROWSER_WORD_MARKERS: &[(&str, &str)] = &[
    ("whatsapp", "WhatsApp"),
    ("telegram", "Telegram"),
    ("discord", "Discord"),
    ("messenger", "Messenger"),
];

fn contains_word(haystack: &str, word: &str) -> bool {
    let h = haystack.to_lowercase();
    let w = word.to_lowercase();
    let mut start = 0;
    while let Some(pos) = h[start..].find(&w) {
        let abs = start + pos;
        let end = abs + w.len();
        let prev_ok = abs == 0
            || !h[..abs]
                .chars()
                .next_back()
                .map(|c| c.is_alphanumeric())
                .unwrap_or(false);
        let next_ok = end >= h.len()
            || !h[end..]
                .chars()
                .next()
                .map(|c| c.is_alphanumeric())
                .unwrap_or(false);
        if prev_ok && next_ok {
            return true;
        }
        start = abs + w.len().max(1);
    }
    false
}

fn is_excluded_system_app(app_name: &str) -> bool {
    let low = app_name.to_lowercase();
    [
        "snipping",
        "screenshot",
        "screen sketch",
        "windows",
        "explorer",
        "security",
        "defender",
        "settings",
        "system",
        "store",
        "update",
        "onedrive",
        "clock",
        "alarm",
        "spotify",
        "vlc",
        "steam",
        "nvidia",
        "realtek",
        "bluetooth",
        "battery",
        "power",
        "usb",
        "clipboard",
        "xbox",
        "github",
        "visual studio",
        "vscode",
        "mail",
        "outlook",
        "gmail",
    ]
    .iter()
    .any(|b| low.contains(b))
}

fn is_browser_app(app_name: &str) -> bool {
    let low = app_name.to_lowercase();
    ["chrome", "edge", "firefox", "brave", "opera", "vivaldi", "arc"]
        .iter()
        .any(|b| low.contains(b))
}

fn is_non_replyable_meta_message(display_app: &str, title: &str, body: &str) -> bool {
    let t = title.trim().to_lowercase();
    let b = body.trim().to_lowercase();
    let app_low = display_app.trim().to_lowercase();

    if b.is_empty() {
        return true;
    }

    let meta_phrases = [
        "checking for new messages",
        "memeriksa pesan baru",
        "syncing messages",
        "menyingkronkan pesan",
        "menyinkronkan pesan",
        "end-to-end encrypted",
        "enkripsi ujung-ke-ujung",
        "backup in progress",
        "cadangan sedang",
        "missed voice call",
        "missed video call",
        "missed call",
        "panggilan tak terjawab",
        "panggilan suara tak terjawab",
        "panggilan video tak terjawab",
        "incoming voice call",
        "incoming video call",
        "panggilan masuk",
        "ongoing call",
        "call ended",
        "panggilan berakhir",
        "update available",
        "pembaruan tersedia",
        "logged in on",
        "signed in",
    ];
    if meta_phrases.iter().any(|p| b.contains(p) || t.contains(p)) {
        return true;
    }

    // Grouped multi-chat summaries (e.g. title="WhatsApp", body="4 messages from 2 chats")
    if (t == app_low || t.is_empty())
        && (b.contains("messages from") || b.contains("pesan dari"))
    {
        return true;
    }

    false
}

fn classify_notification(
    app_name: &str,
    aumid: &str,
    title: &str,
    body: &str,
) -> (bool, bool, String) {
    if is_excluded_system_app(app_name) {
        return (false, false, app_name.to_string());
    }

    let app_low = app_name.trim().to_lowercase();
    let aumid_low = aumid.trim().to_lowercase();

    for (needle, pretty) in DESKTOP_MESSAGING_APPS {
        let matched = if needle.len() <= 4 {
            contains_word(&app_low, needle) || contains_word(&aumid_low, needle)
        } else {
            app_low.contains(needle) || aumid_low.contains(needle)
        };
        if matched {
            let can_reply = !is_non_replyable_meta_message(pretty, title, body);
            return (true, can_reply, (*pretty).to_string());
        }
    }

    // Browser push notifications: match only explicit chat web domains or exact service names in title/body
    if is_browser_app(app_name) {
        let combined = format!("{} {}", title, body).to_lowercase();
        for (origin, pretty) in BROWSER_MESSAGING_ORIGINS {
            if combined.contains(origin) {
                let can_reply = !is_non_replyable_meta_message(pretty, title, body);
                return (true, can_reply, (*pretty).to_string());
            }
        }
        let title_low = title.to_lowercase();
        for (word, pretty) in BROWSER_WORD_MARKERS {
            if contains_word(&title_low, word) || contains_word(&body.to_lowercase(), word) {
                let can_reply = !is_non_replyable_meta_message(pretty, title, body);
                return (true, can_reply, (*pretty).to_string());
            }
        }
    }

    (false, false, app_name.to_string())
}

#[cfg(target_os = "windows")]
fn poll_windows_notifications() -> Vec<OsNotificationItem> {
    use windows::UI::Notifications::Management::{
        UserNotificationListener, UserNotificationListenerAccessStatus,
    };
    use windows::UI::Notifications::{KnownNotificationBindings, NotificationKinds};

    let Ok(listener) = UserNotificationListener::Current() else {
        return Vec::new();
    };

    if listener.GetAccessStatus() != Ok(UserNotificationListenerAccessStatus::Allowed) {
        if listener.GetAccessStatus() == Ok(UserNotificationListenerAccessStatus::Unspecified) {
            let _ = listener.RequestAccessAsync().ok().and_then(|op| op.get().ok());
        }
        if listener.GetAccessStatus() != Ok(UserNotificationListenerAccessStatus::Allowed) {
            return Vec::new();
        }
    }

    let Ok(op) = listener.GetNotificationsAsync(NotificationKinds::Toast) else {
        return Vec::new();
    };
    let Ok(list) = op.get() else {
        return Vec::new();
    };

    let Ok(generic_binding_name) = KnownNotificationBindings::ToastGeneric() else {
        return Vec::new();
    };

    let mut out = Vec::new();
    let count = list.Size().unwrap_or(0);
    for i in 0..count {
        let Ok(n) = list.GetAt(i) else { continue };
        let id = n.Id().unwrap_or(i).to_string();
        let app_info = n.AppInfo().ok();
        let raw_app_name = app_info
            .as_ref()
            .and_then(|a| a.DisplayInfo().ok())
            .and_then(|d| d.DisplayName().ok())
            .map(|s| s.to_string())
            .unwrap_or_else(|| "Windows".to_string());
        let raw_aumid = app_info
            .as_ref()
            .and_then(|a| a.AppUserModelId().ok())
            .map(|s| s.to_string())
            .unwrap_or_default();

        let mut lines = Vec::new();
        if let Ok(inner) = n.Notification() {
            if let Ok(visual) = inner.Visual() {
                if let Ok(binding) = visual.GetBinding(&generic_binding_name) {
                    if let Ok(elems) = binding.GetTextElements() {
                        let ec = elems.Size().unwrap_or(0);
                        for j in 0..ec {
                            if let Ok(el) = elems.GetAt(j) {
                                if let Ok(txt) = el.Text() {
                                    let s = txt.to_string();
                                    if !s.trim().is_empty() {
                                        lines.push(s);
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        let title = lines.first().cloned().unwrap_or_else(|| raw_app_name.clone());
        let body = if lines.len() > 1 {
            lines[1..].join(" — ")
        } else {
            String::new()
        };

        let (is_messaging, can_reply, display_app) =
            classify_notification(&raw_app_name, &raw_aumid, &title, &body);

        out.push(OsNotificationItem {
            id,
            app_name: display_app,
            title,
            body,
            is_messaging,
            can_reply,
            timestamp: chrono::Utc::now().timestamp_millis(),
        });
    }
    out
}

pub async fn start_notification_watcher(app: AppHandle) {
    let mut seen_ids: HashSet<String> = HashSet::new();
    let mut initialized = false;

    loop {
        sleep(Duration::from_secs(2)).await;

        let cfg = crate::settings::get_settings(app.clone());
        if !cfg.hud_enabled || !cfg.hud_windows_notif {
            continue;
        }

        #[cfg(target_os = "windows")]
        let items = tokio::task::spawn_blocking(poll_windows_notifications)
            .await
            .unwrap_or_default();

        #[cfg(not(target_os = "windows"))]
        let items: Vec<OsNotificationItem> = Vec::new();

        if !initialized {
            for item in &items {
                seen_ids.insert(item.id.clone());
            }
            initialized = true;
            continue;
        }

        for item in items {
            if seen_ids.insert(item.id.clone()) {
                if cfg.notif_messaging_only && !item.is_messaging {
                    continue;
                }
                let _ = app.emit("gravi:os-notification", &item);
            }
        }

        if seen_ids.len() > 300 {
            seen_ids.clear();
        }
    }
}

fn extract_sender_candidates(raw_sender: &str) -> Vec<String> {
    let trimmed = raw_sender.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    // Group notifications often look like "Group Name: Sender Name" or "Sender @ Group"
    if let Some((left, _right)) = trimmed.split_once(':') {
        let l = left.trim();
        if l.len() >= 2 {
            out.push(l.to_string());
        }
    }
    if let Some((left, _right)) = trimmed.split_once('@') {
        let l = left.trim();
        if l.len() >= 2 {
            out.push(l.to_string());
        }
    }
    if !out.iter().any(|x| x.eq_ignore_ascii_case(trimmed)) {
        out.push(trimmed.to_string());
    }
    out
}

#[tauri::command]
pub async fn reply_os_notification(
    app_name: String,
    sender_title: Option<String>,
    reply_text: String,
) -> Result<String, String> {
    let text = reply_text.trim().to_string();
    if text.is_empty() {
        return Err("Pesan balasan kosong.".into());
    }

    #[cfg(target_os = "windows")]
    {
        let app_clone = app_name.clone();
        let sender_raw = sender_title.unwrap_or_default();
        let sender_candidates = extract_sender_candidates(&sender_raw);
        let sender_primary = sender_candidates.first().cloned().unwrap_or_default();
        let txt_clone = text.clone();
        let outcome = tokio::task::spawn_blocking(move || -> Result<String, String> {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x08000000;

            let ps = r#"
$ErrorActionPreference = 'SilentlyContinue'
$appQuery = [string]$env:GRAVI_APP
$senderQuery = [string]$env:GRAVI_SENDER
$replyMsg = [string]$env:GRAVI_REPLY_TEXT
Set-Clipboard -Value $replyMsg

Add-Type -AssemblyName UIAutomationClient
Add-Type -AssemblyName UIAutomationTypes
Add-Type -TypeDefinition @"
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Text;
public class ChatWindowFinder {
    public delegate bool EnumWindowsProc(IntPtr hWnd, IntPtr lParam);
    [DllImport("user32.dll")] public static extern bool EnumWindows(EnumWindowsProc lpEnumFunc, IntPtr lParam);
    [DllImport("user32.dll")] public static extern int GetWindowText(IntPtr hWnd, StringBuilder lpString, int nMaxCount);
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr hWnd);
    [DllImport("user32.dll")] public static extern bool IsIconic(IntPtr hWnd);
    [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr hWnd, int nCmdShow);
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr hWnd);
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr hWnd, out uint pid);
    [DllImport("user32.dll")] public static extern bool AttachThreadInput(uint idAttach, uint idAttachTo, bool fAttach);
    [DllImport("kernel32.dll")] public static extern uint GetCurrentThreadId();
    [DllImport("user32.dll")] public static extern bool SetCursorPos(int X, int Y);
    [DllImport("user32.dll")] public static extern void mouse_event(uint dwFlags, int dx, int dy, uint dwData, UIntPtr dwExtraInfo);

    private static readonly string[] Browsers = new[] { "chrome", "msedge", "brave", "firefox", "opera", "vivaldi", "arc" };
    private static readonly string[] Blocked = new[] { "winword", "excel", "powerpnt", "code", "notepad", "notepad++", "gravi" };

    public static string GetTitle(IntPtr hWnd) {
        var sb = new StringBuilder(256);
        GetWindowText(hWnd, sb, 256);
        return sb.ToString();
    }

    public static string GetProc(IntPtr hWnd) {
        uint pid = 0;
        GetWindowThreadProcessId(hWnd, out pid);
        try { return System.Diagnostics.Process.GetProcessById((int)pid).ProcessName.ToLowerInvariant(); } catch { return ""; }
    }

    public static bool IsBrowserProc(string proc) {
        foreach (var br in Browsers) if (proc == br) return true;
        return false;
    }

    public static void FocusHwnd(IntPtr hWnd) {
        if (hWnd == IntPtr.Zero) return;
        uint dummy;
        uint targetThread = GetWindowThreadProcessId(hWnd, out dummy);
        uint curThread = GetCurrentThreadId();
        AttachThreadInput(curThread, targetThread, true);
        if (IsIconic(hWnd)) ShowWindow(hWnd, 9);
        SetForegroundWindow(hWnd);
        AttachThreadInput(curThread, targetThread, false);
    }

    public static void ClickPoint(int x, int y) {
        SetCursorPos(x, y);
        System.Threading.Thread.Sleep(40);
        mouse_event(0x0002, 0, 0, 0, UIntPtr.Zero);
        System.Threading.Thread.Sleep(25);
        mouse_event(0x0004, 0, 0, 0, UIntPtr.Zero);
    }

    public static IntPtr FindDesktopOrPwa(string appQ, string senderQ) {
        IntPtr found = IntPtr.Zero;
        string aq = (appQ ?? "").ToLowerInvariant().Trim();
        string sq = (senderQ ?? "").ToLowerInvariant().Trim();
        if (string.IsNullOrEmpty(aq)) return IntPtr.Zero;
        EnumWindows((hWnd, lParam) => {
            if (!IsWindowVisible(hWnd)) return true;
            string proc = GetProc(hWnd);
            foreach (var b in Blocked) if (proc == b) return true;
            string title = GetTitle(hWnd).ToLowerInvariant();
            if (string.IsNullOrEmpty(title)) return true;
            if (title.Contains("google docs") || title.Contains("google sheets") || title.Contains("google slides")) return true;
            bool isBrowser = IsBrowserProc(proc);
            if (!isBrowser && (proc.Contains(aq) || title.Contains(aq) || (!string.IsNullOrEmpty(sq) && title.Contains(sq) && proc == "applicationframehost"))) {
                found = hWnd;
                return false;
            }
            if (isBrowser && (title.Contains(aq) || (!string.IsNullOrEmpty(sq) && title.Contains(sq)))) {
                found = hWnd;
                return false;
            }
            return true;
        }, IntPtr.Zero);
        return found;
    }

    public static IntPtr[] ListBrowserWindows() {
        var list = new List<IntPtr>();
        EnumWindows((hWnd, lParam) => {
            if (!IsWindowVisible(hWnd)) return true;
            if (IsBrowserProc(GetProc(hWnd))) list.Add(hWnd);
            return true;
        }, IntPtr.Zero);
        return list.ToArray();
    }
}
"@

$aqLow = $appQuery.ToLowerInvariant().Trim()
$sqLow = $senderQuery.ToLowerInvariant().Trim()
$targetHwnd = [ChatWindowFinder]::FindDesktopOrPwa($appQuery, $senderQuery)

if ($targetHwnd -eq [IntPtr]::Zero) {
    $browsers = [ChatWindowFinder]::ListBrowserWindows()
    $tabCond = New-Object System.Windows.Automation.PropertyCondition([System.Windows.Automation.AutomationElement]::ControlTypeProperty, [System.Windows.Automation.ControlType]::TabItem)
    foreach ($bh in $browsers) {
        $root = [System.Windows.Automation.AutomationElement]::FromHandle($bh)
        if ($null -eq $root) { continue }
        $tabs = $root.FindAll([System.Windows.Automation.TreeScope]::Descendants, $tabCond)
        foreach ($tab in $tabs) {
            $tname = ($tab.Current.Name).ToLowerInvariant()
            $tabMatch = ($aqLow -ne '' -and $tname.Contains($aqLow)) -or ($sqLow -ne '' -and $tname.Contains($sqLow))
            if ($tabMatch) {
                [ChatWindowFinder]::FocusHwnd($bh)
                Start-Sleep -Milliseconds 180
                $selPat = $null
                $invPat = $null
                if ($tab.TryGetCurrentPattern([System.Windows.Automation.SelectionItemPattern]::Pattern, [ref]$selPat)) {
                    $selPat.Select()
                    Start-Sleep -Milliseconds 260
                    $targetHwnd = $bh
                    break
                } elseif ($tab.TryGetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern, [ref]$invPat)) {
                    $invPat.Invoke()
                    Start-Sleep -Milliseconds 260
                    $targetHwnd = $bh
                    break
                } else {
                    $tr = $tab.Current.BoundingRectangle
                    if ($tr.Width -gt 10 -and $tr.Height -gt 10) {
                        [ChatWindowFinder]::ClickPoint([int]($tr.Left + $tr.Width / 2), [int]($tr.Top + $tr.Height / 2))
                        Start-Sleep -Milliseconds 260
                        $targetHwnd = $bh
                        break
                    }
                }
            }
        }
        if ($targetHwnd -ne [IntPtr]::Zero) { break }
    }
}

if ($targetHwnd -eq [IntPtr]::Zero) {
    Write-Output "NOT_FOUND"
    exit
}

[ChatWindowFinder]::FocusHwnd($targetHwnd)
Start-Sleep -Milliseconds 260

$finalTitle = ([ChatWindowFinder]::GetTitle($targetHwnd)).ToLowerInvariant()
$finalProc = [ChatWindowFinder]::GetProc($targetHwnd)
$procOrTitleMatches = ($finalProc.Contains($aqLow)) -or ($finalTitle.Contains($aqLow)) -or ($sqLow -ne '' -and $finalTitle.Contains($sqLow))
if ($finalTitle.Contains("google docs") -or $finalTitle.Contains("google sheets") -or (-not $procOrTitleMatches)) {
    Write-Output "UNVERIFIED_WINDOW"
    exit
}

$rootEl = [System.Windows.Automation.AutomationElement]::FromHandle($targetHwnd)

function Test-SenderInHeader($root, [string]$sq, [string]$titleLow) {
    if ([string]::IsNullOrEmpty($sq)) { return $true }
    if ($titleLow.Contains($sq)) { return $true }
    $winRect = $root.Current.BoundingRectangle
    $headerBottom = $winRect.Top + [Math]::Max(180, $winRect.Height * 0.24)
    $chatLeft = $winRect.Left + ($winRect.Width * 0.22)
    $txtCond = New-Object System.Windows.Automation.PropertyCondition([System.Windows.Automation.AutomationElement]::ControlTypeProperty, [System.Windows.Automation.ControlType]::Text)
    $btnCond = New-Object System.Windows.Automation.PropertyCondition([System.Windows.Automation.AutomationElement]::ControlTypeProperty, [System.Windows.Automation.ControlType]::Button)
    $hdrCond = New-Object System.Windows.Automation.OrCondition($txtCond, $btnCond)
    $els = $root.FindAll([System.Windows.Automation.TreeScope]::Descendants, $hdrCond)
    foreach ($el in $els) {
        $n = ($el.Current.Name).ToLowerInvariant()
        if ([string]::IsNullOrEmpty($n) -or (-not $n.Contains($sq))) { continue }
        $r = $el.Current.BoundingRectangle
        if ($r.Width -gt 4 -and $r.Top -ge $winRect.Top -and $r.Top -le $headerBottom -and $r.Left -ge $chatLeft) {
            return $true
        }
    }
    return $false
}

$senderMatched = Test-SenderInHeader $rootEl $sqLow $finalTitle

if (-not $senderMatched -and $sqLow -ne '') {
    $liCond = New-Object System.Windows.Automation.PropertyCondition([System.Windows.Automation.AutomationElement]::ControlTypeProperty, [System.Windows.Automation.ControlType]::ListItem)
    $tiCond = New-Object System.Windows.Automation.PropertyCondition([System.Windows.Automation.AutomationElement]::ControlTypeProperty, [System.Windows.Automation.ControlType]::TreeItem)
    $chatCond = New-Object System.Windows.Automation.OrCondition($liCond, $tiCond)
    $items = $rootEl.FindAll([System.Windows.Automation.TreeScope]::Descendants, $chatCond)
    foreach ($it in $items) {
        $iname = ($it.Current.Name).ToLowerInvariant()
        if ([string]::IsNullOrEmpty($iname)) { continue }
        if ($iname.Contains($sqLow)) {
            $ir = $it.Current.BoundingRectangle
            if ($ir.Width -gt 20 -and $ir.Height -gt 12) {
                $inv = $null
                $sel = $null
                if ($it.TryGetCurrentPattern([System.Windows.Automation.SelectionItemPattern]::Pattern, [ref]$sel)) {
                    $sel.Select()
                } elseif ($it.TryGetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern, [ref]$inv)) {
                    $inv.Invoke()
                } else {
                    [ChatWindowFinder]::ClickPoint([int]($ir.Left + $ir.Width / 2), [int]($ir.Top + $ir.Height / 2))
                }
                Start-Sleep -Milliseconds 260
                $finalTitle = ([ChatWindowFinder]::GetTitle($targetHwnd)).ToLowerInvariant()
                $senderMatched = Test-SenderInHeader $rootEl $sqLow $finalTitle
                if (-not $senderMatched) { $senderMatched = $true }
                break
            }
        }
    }
}

if (-not $senderMatched -and $sqLow -ne '') {
    Write-Output "NEED_CHAT"
    exit
}

$editCond = New-Object System.Windows.Automation.PropertyCondition([System.Windows.Automation.AutomationElement]::ControlTypeProperty, [System.Windows.Automation.ControlType]::Edit)
$docCond = New-Object System.Windows.Automation.PropertyCondition([System.Windows.Automation.AutomationElement]::ControlTypeProperty, [System.Windows.Automation.ControlType]::Document)
$orCond = New-Object System.Windows.Automation.OrCondition($editCond, $docCond)
$inputs = $rootEl.FindAll([System.Windows.Automation.TreeScope]::Descendants, $orCond)

$bestInput = $null
$bestScore = -1
foreach ($el in $inputs) {
    if (-not $el.Current.IsKeyboardFocusable -or -not $el.Current.IsEnabled) { continue }
    $name = ($el.Current.Name).ToLowerInvariant()
    if ($name -match 'search|cari|address|alamat|url|filter|omnibox') { continue }
    $rect = $el.Current.BoundingRectangle
    if ($rect.Width -lt 60 -or $rect.Height -lt 14) { continue }
    $score = [int]$rect.Top
    if ($name -match 'message|pesan|ketik|type a message|reply|balas|chat|write|kirim') { $score += 10000 }
    if ($score -gt $bestScore) {
        $bestScore = $score
        $bestInput = $el
    }
}

if ($null -ne $bestInput) {
    $ir = $bestInput.Current.BoundingRectangle
    if ($ir.Width -gt 20 -and $ir.Height -gt 10) {
        [ChatWindowFinder]::ClickPoint([int]($ir.Left + [Math]::Min($ir.Width / 2, 120)), [int]($ir.Top + $ir.Height / 2))
    } else {
        $bestInput.SetFocus()
    }
    Start-Sleep -Milliseconds 140
    $ws = New-Object -ComObject WScript.Shell
    $ws.SendKeys('^v')
    Start-Sleep -Milliseconds 140
    $ws.SendKeys('{ENTER}')
    Write-Output "SENT"
} else {
    Write-Output "FOCUSED_ONLY"
}
"#;

            let out = std::process::Command::new("powershell")
                .args(["-NoProfile", "-NonInteractive", "-Command", ps])
                .env("GRAVI_APP", &app_clone)
                .env("GRAVI_SENDER", &sender_primary)
                .env("GRAVI_REPLY_TEXT", &txt_clone)
                .creation_flags(CREATE_NO_WINDOW)
                .output()
                .map_err(|e| format!("Gagal memproses balasan untuk {}: {}", app_clone, e))?;

            let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
            let target_label = if sender_primary.is_empty() {
                app_clone.clone()
            } else {
                format!("{} ({})", app_clone, sender_primary)
            };

            if stdout.contains("SENT") {
                Ok(format!("✓ Balasan terkirim ke {}", target_label))
            } else if stdout.contains("NEED_CHAT") || stdout.contains("FOCUSED_ONLY") {
                Ok(format!(
                    "{} dibuka — klik chat tujuan lalu Ctrl+V (balasan tersalin)",
                    target_label
                ))
            } else {
                Ok(format!(
                    "Jendela/tab {} tidak ditemukan — balasan disalin ke clipboard (Ctrl+V)",
                    app_clone
                ))
            }
        })
        .await
        .map_err(|e| e.to_string())??;

        return Ok(outcome);
    }

    #[cfg(not(target_os = "windows"))]
    {
        let _ = (sender_title, crate::ai_monitor::focus_ai_window(app_name.clone()));
        Ok(format!("Membuka {} untuk membalas", app_name))
    }
}

#[tauri::command]
pub fn get_notification_access_status() -> String {
    #[cfg(target_os = "windows")]
    {
        use windows::UI::Notifications::Management::{
            UserNotificationListener, UserNotificationListenerAccessStatus,
        };
        let Ok(listener) = UserNotificationListener::Current() else {
            return "unsupported".into();
        };
        match listener.GetAccessStatus() {
            Ok(UserNotificationListenerAccessStatus::Allowed) => "allowed".into(),
            Ok(UserNotificationListenerAccessStatus::Denied) => "denied".into(),
            Ok(UserNotificationListenerAccessStatus::Unspecified) => "unspecified".into(),
            _ => "unsupported".into(),
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        "unsupported".into()
    }
}

#[tauri::command]
pub fn open_notification_settings() -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x08000000;
        let _ = std::process::Command::new("cmd")
            .args(["/C", "start", "ms-settings:notifications"])
            .creation_flags(CREATE_NO_WINDOW)
            .spawn();
    }
    Ok(())
}

#[tauri::command]
pub fn trigger_test_notification(app: AppHandle) {
    let _ = app.emit(
        "gravi:os-notification",
        OsNotificationItem {
            id: format!("test-{}", chrono::Utc::now().timestamp_millis()),
            app_name: "WhatsApp".into(),
            title: "Budi Santoso".into(),
            body: "Halo! Jadi lanjut meeting jam 8 malam ini?".into(),
            is_messaging: true,
            can_reply: true,
            timestamp: chrono::Utc::now().timestamp_millis(),
        },
    );
}

#[cfg(test)]
mod tests {
    use super::{classify_notification, extract_sender_candidates};

    #[test]
    fn real_chat_messages_are_replyable() {
        let (msg, reply, app) = classify_notification(
            "WhatsApp",
            "5319275A.WhatsAppDesktop_cv1g1gvanyjgm!App",
            "Budi Santoso",
            "Halo, jadi meeting jam 8?",
        );
        assert!(msg);
        assert!(reply);
        assert_eq!(app, "WhatsApp");

        let (msg2, reply2, app2) = classify_notification(
            "Mozilla Firefox",
            "",
            "web.whatsapp.com - Siti",
            "Sudah dikirim ya",
        );
        assert!(msg2);
        assert!(reply2);
        assert_eq!(app2, "WhatsApp");
    }

    #[test]
    fn non_chat_words_in_browser_or_apps_do_not_trigger_reply() {
        let (msg1, reply1, _) = classify_notification(
            "Firefox",
            "",
            "Next.js Release Notes",
            "Check the command line timeline and X features online",
        );
        assert!(!msg1);
        assert!(!reply1);

        let (msg2, reply2, _) = classify_notification(
            "Xbox",
            "",
            "Achievement unlocked",
            "100G earned",
        );
        assert!(!msg2);
        assert!(!reply2);
    }

    #[test]
    fn whatsapp_meta_or_call_notifications_hide_reply_box() {
        let (msg1, reply1, _) = classify_notification(
            "WhatsApp",
            "",
            "WhatsApp",
            "Checking for new messages",
        );
        assert!(msg1);
        assert!(!reply1);

        let (msg2, reply2, _) = classify_notification(
            "WhatsApp",
            "",
            "Budi Santoso",
            "Panggilan suara tak terjawab",
        );
        assert!(msg2);
        assert!(!reply2);

        let (msg3, reply3, _) = classify_notification("Discord", "", "Discord", "");
        assert!(msg3);
        assert!(!reply3);
    }

    #[test]
    fn sender_candidates_extract_group_and_contact() {
        assert_eq!(
            extract_sender_candidates("MRT R&D: Budi"),
            vec!["MRT R&D".to_string(), "MRT R&D: Budi".to_string()]
        );
        assert_eq!(
            extract_sender_candidates("Budi Santoso"),
            vec!["Budi Santoso".to_string()]
        );
    }
}
