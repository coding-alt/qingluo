//! Windows implementation. Screen capture, input, clipboard and window enumeration are shared
//! (`common.rs`); accessibility, OCR, background input and app launching use Windows PowerShell
//! and the .NET UIAutomation / WinRT OCR APIs so no extra native SDK is needed at build time.
use super::common;
use crate::types::*;
use std::path::Path;
use std::process::Command;

const PS_PRELUDE: &str = "[Console]::OutputEncoding=[Text.Encoding]::UTF8; $ErrorActionPreference='Stop'; ";

fn run_ps(script: &str, args: &[&str]) -> PlatformResult<String> {
    let mut cmd = Command::new("powershell");
    cmd.args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", &format!("{PS_PRELUDE}{script}")]);
    for (i, a) in args.iter().enumerate() {
        cmd.env(format!("QINGLUO_ARG{i}"), a);
    }
    let out = cmd.output().map_err(|e| PlatformError::new(format!("无法启动 PowerShell：{e}")))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        return Err(PlatformError::new(format!("系统自动化脚本失败：{}", err.chars().take(240).collect::<String>())));
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

const ENUM_UIA: &str = r#"
Add-Type -AssemblyName UIAutomationClient; Add-Type -AssemblyName UIAutomationTypes;
Add-Type -TypeDefinition 'using System; using System.Runtime.InteropServices; public class QlDpi { [DllImport(\"user32.dll\")] public static extern bool SetProcessDPIAware(); }';
[void][QlDpi]::SetProcessDPIAware();
$targetPid = [int]$env:QINGLUO_ARG0;
$root = [System.Windows.Automation.AutomationElement]::RootElement;
$cond = New-Object System.Windows.Automation.PropertyCondition([System.Windows.Automation.AutomationElement]::ProcessIdProperty, $targetPid);
$wins = $root.FindAll([System.Windows.Automation.TreeScope]::Children, $cond);
$out = @();
$want = -1; if ($env:QINGLUO_ARG1) { $want = [int]$env:QINGLUO_ARG1 }
$idx = 0;
foreach ($w in $wins) {
  $all = $w.FindAll([System.Windows.Automation.TreeScope]::Descendants, [System.Windows.Automation.Condition]::TrueCondition);
  foreach ($e in $all) {
    $c = $e.Current; $ct = $c.ControlType.ProgrammaticName -replace 'ControlType\.','';
    $ok = @('Button','CheckBox','RadioButton','ComboBox','Edit','Hyperlink','ListItem','MenuItem','TabItem','Text','TreeItem','Spinner','Slider','SplitButton','Document') -contains $ct;
    if (-not $ok) { continue }
    if ($ct -eq 'Text' -and [string]::IsNullOrWhiteSpace($c.Name)) { continue }
    if ($ct -eq 'Document') { continue }
    $r = $c.BoundingRectangle; if ($r.Width -lt 2 -or $r.Height -lt 2) { continue }
    if ($want -ge 0) {
      if ($idx -eq $want) {
        $done = $false;
        try { $p = $e.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern); $p.Invoke(); $done = $true } catch {}
        if (-not $done) { try { $p = $e.GetCurrentPattern([System.Windows.Automation.SelectionItemPattern]::Pattern); $p.Select(); $done = $true } catch {} }
        if (-not $done) { try { $p = $e.GetCurrentPattern([System.Windows.Automation.TogglePattern]::Pattern); $p.Toggle(); $done = $true } catch {} }
        if (-not $done) { try { $p = $e.GetCurrentPattern([System.Windows.Automation.ExpandCollapsePattern]::Pattern); $p.Expand(); $done = $true } catch {} }
        if (-not $done) { try { $e.SetFocus(); $done = $true } catch {} }
        if ($done) { 'OK' } else { 'UNSUPPORTED' }
        exit 0
      }
      $idx++; continue
    }
    $lbl = $c.Name; if ([string]::IsNullOrWhiteSpace($lbl) -and $ct -eq 'Edit') { $lbl = '输入框' }
    $out += [pscustomobject]@{ role=$ct; label=[string]$lbl; x=[math]::Round($r.X); y=[math]::Round($r.Y); w=[math]::Round($r.Width); h=[math]::Round($r.Height); secure=[bool]$c.IsPassword; enabled=[bool]$c.IsEnabled; id=[string]$c.AutomationId };
    $idx++;
    if ($out.Count -ge 80) { break }
  }
  if ($out.Count -ge 80 -and $want -lt 0) { break }
}
if ($want -ge 0) { 'MISSING'; exit 0 }
ConvertTo-Json -InputObject @($out) -Compress -Depth 3
"#;

fn role_cn(role: &str) -> String {
    match role {
        "Button" => "按钮", "CheckBox" => "复选框", "RadioButton" => "单选框", "ComboBox" => "下拉菜单", "Edit" => "输入框", "Hyperlink" => "链接",
        "ListItem" => "列表项", "MenuItem" => "菜单项", "TabItem" => "标签页", "Text" => "文本", "TreeItem" => "树节点", "Spinner" => "步进器", "Slider" => "滑块", "SplitButton" => "分裂按钮", "Document" => "文档",
        _ => role,
    }.to_string()
}

/// Windows 下前台是轻落时，退回使用其它可见窗口列表（见 `list_other_targets`）。
pub fn target_behind_self() -> PlatformResult<Option<AppTarget>> { Ok(None) }

pub fn ax_elements(target: &AppTarget) -> PlatformResult<Vec<AxElement>> {
    let raw = run_ps(ENUM_UIA, &[&target.pid.to_string()])?;
    if raw.is_empty() { return Ok(vec![]); }
    let arr: Vec<serde_json::Value> = serde_json::from_str(&raw).unwrap_or_default();
    let mut out = Vec::new();
    for (i, v) in arr.iter().enumerate() {
        let role = v.get("role").and_then(|x| x.as_str()).unwrap_or("").to_string();
        let label = v.get("label").and_then(|x| x.as_str()).unwrap_or("").trim().to_string();
        let r = |k: &str| v.get(k).and_then(|x| x.as_f64()).unwrap_or(0.0);
        let frame = Some([r("x"), r("y"), r("w"), r("h")]);
        let secure = v.get("secure").and_then(|x| x.as_bool()).unwrap_or(false);
        let enabled = v.get("enabled").and_then(|x| x.as_bool()).unwrap_or(true);
        let label = if label.is_empty() { role_cn(&role) } else { label };
        let fingerprint = format!("{}|{}|{:.0},{:.0},{:.0},{:.0}", role, label, frame.unwrap()[0], frame.unwrap()[1], frame.unwrap()[2], frame.unwrap()[3]);
        out.push(AxElement { index: i as u32, role: role_cn(&role), label, value: None, frame, secure, enabled, fingerprint });
    }
    Ok(out)
}

pub fn ax_press(target: &AppTarget, element: &AxElement) -> PlatformResult<()> {
    if element.secure { return Err(PlatformError::new("出于隐私保护，轻落不会操作密码或安全输入框。")); }
    common::mark_agent_action();
    let res = run_ps(ENUM_UIA, &[&target.pid.to_string(), &element.index.to_string()])?;
    match res.trim() {
        "OK" => Ok(()),
        "MISSING" => Err(PlatformError::new(format!("元素 #{} 已不存在，界面可能已经变化，请重新观察后再试。", element.index))),
        "UNSUPPORTED" => Err(PlatformError::new(format!("「{}」不支持自动点击。可以切换到接管模式用鼠标点击。", element.label))),
        other => Err(PlatformError::new(format!("自动点击返回了未知结果：{other}"))),
    }
}

const FOCUS_PS: &str = r#"
Add-Type -AssemblyName UIAutomationClient; Add-Type -AssemblyName UIAutomationTypes;
$targetPid = [int]$env:QINGLUO_ARG0; $want = [int]$env:QINGLUO_ARG1;
$root = [System.Windows.Automation.AutomationElement]::RootElement;
$cond = New-Object System.Windows.Automation.PropertyCondition([System.Windows.Automation.AutomationElement]::ProcessIdProperty, $targetPid);
$wins = $root.FindAll([System.Windows.Automation.TreeScope]::Children, $cond); $idx = 0;
foreach ($w in $wins) {
  foreach ($e in $w.FindAll([System.Windows.Automation.TreeScope]::Descendants, [System.Windows.Automation.Condition]::TrueCondition)) {
    $c = $e.Current; $ct = $c.ControlType.ProgrammaticName -replace 'ControlType\.','';
    if (-not (@('Button','CheckBox','RadioButton','ComboBox','Edit','Hyperlink','ListItem','MenuItem','TabItem','Text','TreeItem','Spinner','Slider','SplitButton') -contains $ct)) { continue }
    if ($ct -eq 'Text' -and [string]::IsNullOrWhiteSpace($c.Name)) { continue }
    $r = $c.BoundingRectangle; if ($r.Width -lt 2 -or $r.Height -lt 2) { continue }
    if ($idx -eq $want) { $e.SetFocus(); 'OK'; exit 0 }
    $idx++
  }
}
'MISSING'
"#;

pub fn ax_focus(target: &AppTarget, element: &AxElement) -> PlatformResult<()> {
    if element.secure { return Err(PlatformError::new("出于隐私保护，轻落不会聚焦密码框。")); }
    common::mark_agent_action();
    match run_ps(FOCUS_PS, &[&target.pid.to_string(), &element.index.to_string()])?.trim() {
        "OK" => Ok(()),
        _ => Err(PlatformError::new(format!("无法聚焦「{}」，界面可能已经变化。", element.label))),
    }
}

const SET_TEXT_PS: &str = r#"
Add-Type -AssemblyName UIAutomationClient; Add-Type -AssemblyName UIAutomationTypes;
$targetPid = [int]$env:QINGLUO_ARG0; $want = [int]$env:QINGLUO_ARG1; $text = [System.Text.Encoding]::UTF8.GetString([Convert]::FromBase64String($env:QINGLUO_ARG2));
$root = [System.Windows.Automation.AutomationElement]::RootElement;
$cond = New-Object System.Windows.Automation.PropertyCondition([System.Windows.Automation.AutomationElement]::ProcessIdProperty, $targetPid);
$wins = $root.FindAll([System.Windows.Automation.TreeScope]::Children, $cond); $idx = 0;
foreach ($w in $wins) {
  foreach ($e in $w.FindAll([System.Windows.Automation.TreeScope]::Descendants, [System.Windows.Automation.Condition]::TrueCondition)) {
    $c = $e.Current; $ct = $c.ControlType.ProgrammaticName -replace 'ControlType\.','';
    if (-not (@('Button','CheckBox','RadioButton','ComboBox','Edit','Hyperlink','ListItem','MenuItem','TabItem','Text','TreeItem','Spinner','Slider','SplitButton') -contains $ct)) { continue }
    if ($ct -eq 'Text' -and [string]::IsNullOrWhiteSpace($c.Name)) { continue }
    $r = $c.BoundingRectangle; if ($r.Width -lt 2 -or $r.Height -lt 2) { continue }
    if ($idx -eq $want) {
      if ($c.IsPassword) { 'SECURE'; exit 0 }
      try { $p = $e.GetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern); $p.SetValue($text); 'OK' } catch { $e.SetFocus(); 'FOCUSED' }
      exit 0
    }
    $idx++
  }
}
'MISSING'
"#;

pub fn ax_set_text(target: &AppTarget, element: &AxElement, text: &str) -> PlatformResult<()> {
    if element.secure { return Err(PlatformError::new("出于隐私保护，轻落不会向密码框输入内容。")); }
    common::mark_agent_action();
    let b64 = base64::Engine::encode(&base64::engine::general_purpose::STANDARD, text.as_bytes());
    match run_ps(SET_TEXT_PS, &[&target.pid.to_string(), &element.index.to_string(), &b64])?.trim() {
        "OK" => Ok(()),
        "FOCUSED" => { background_paste(target.pid, text)?; Ok(()) }
        "SECURE" => Err(PlatformError::new("出于隐私保护，轻落不会向密码框输入内容。")),
        "MISSING" => Err(PlatformError::new(format!("元素 #{} 已不存在，界面可能已经变化。", element.index))),
        other => Err(PlatformError::new(format!("输入失败：{other}"))),
    }
}

pub fn secure_focus(_target: Option<&AppTarget>) -> bool { false }

// ---------- OCR via Windows.Media.Ocr ----------

const OCR_PS: &str = r#"
Add-Type -AssemblyName System.Runtime.WindowsRuntime;
$null = [Windows.Storage.StorageFile, Windows.Storage, ContentType=WindowsRuntime];
$null = [Windows.Media.Ocr.OcrEngine, Windows.Foundation, ContentType=WindowsRuntime];
$null = [Windows.Graphics.Imaging.BitmapDecoder, Windows.Foundation, ContentType=WindowsRuntime];
$asTask = ([System.WindowsRuntimeSystemExtensions].GetMethods() | Where-Object { $_.Name -eq 'AsTask' -and $_.GetParameters().Count -eq 1 -and $_.GetParameters()[0].ParameterType.Name -eq 'IAsyncOperation`1' })[0];
function Await($op, $type) { $task = $asTask.MakeGenericMethod($type).Invoke($null, @($op)); $task.Wait(-1) | Out-Null; $task.Result }
$file = Await ([Windows.Storage.StorageFile]::GetFileFromPathAsync($env:QINGLUO_ARG0)) ([Windows.Storage.StorageFile]);
$stream = Await ($file.OpenAsync([Windows.Storage.FileAccessMode]::Read)) ([Windows.Storage.Streams.IRandomAccessStream]);
$decoder = Await ([Windows.Graphics.Imaging.BitmapDecoder]::CreateAsync($stream)) ([Windows.Graphics.Imaging.BitmapDecoder]);
$bitmap = Await ($decoder.GetSoftwareBitmapAsync()) ([Windows.Graphics.Imaging.SoftwareBitmap]);
$engine = [Windows.Media.Ocr.OcrEngine]::TryCreateFromUserProfileLanguages();
if ($null -eq $engine) { '[]'; exit 0 }
$result = Await ($engine.RecognizeAsync($bitmap)) ([Windows.Media.Ocr.OcrResult]);
$out = @();
foreach ($line in $result.Lines) {
  $words = $line.Words; if ($words.Count -eq 0) { continue }
  $x = ($words | ForEach-Object { $_.BoundingRect.X } | Measure-Object -Minimum).Minimum;
  $y = ($words | ForEach-Object { $_.BoundingRect.Y } | Measure-Object -Minimum).Minimum;
  $r = ($words | ForEach-Object { $_.BoundingRect.X + $_.BoundingRect.Width } | Measure-Object -Maximum).Maximum;
  $b = ($words | ForEach-Object { $_.BoundingRect.Y + $_.BoundingRect.Height } | Measure-Object -Maximum).Maximum;
  $out += [pscustomobject]@{ t=[string]$line.Text; c=0.8; bbox=@([int]$x,[int]$y,[int]($r-$x),[int]($b-$y)) }
}
ConvertTo-Json -InputObject @($out) -Compress -Depth 3
"#;

pub fn ocr(frame: &Frame) -> PlatformResult<Vec<OcrLine>> {
    let path = std::env::temp_dir().join(format!("qingluo-ocr-{}-{}.jpg", std::process::id(), frame.captured_at_ms));
    std::fs::write(&path, &frame.jpeg).map_err(|e| PlatformError::new(format!("无法写入临时截图：{e}")))?;
    let res = run_ps(OCR_PS, &[&path.to_string_lossy()]);
    let _ = std::fs::remove_file(&path);
    let raw = res?;
    if raw.is_empty() { return Ok(vec![]); }
    let arr: Vec<serde_json::Value> = serde_json::from_str(&raw).unwrap_or_default();
    let mut out = Vec::new();
    for v in arr {
        let t = v.get("t").and_then(|x| x.as_str()).unwrap_or("").trim().to_string();
        if t.is_empty() { continue; }
        let bb = v.get("bbox").and_then(|x| x.as_array()).cloned().unwrap_or_default();
        let g = |i: usize| bb.get(i).and_then(|x| x.as_i64()).unwrap_or(0) as i32;
        out.push(OcrLine { text: t, confidence: v.get("c").and_then(|x| x.as_f64()).unwrap_or(0.8) as f32, bbox: [g(0), g(1), g(2).max(1), g(3).max(1)] });
    }
    Ok(out)
}

// ---------- Background input via PostMessage ----------

const WIN32_PRELUDE: &str = r#"
Add-Type -TypeDefinition @"
using System; using System.Runtime.InteropServices;
public class QlWin {
  [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr hWnd, uint Msg, IntPtr wParam, IntPtr lParam);
  [DllImport("user32.dll")] public static extern bool ScreenToClient(IntPtr hWnd, ref POINT lpPoint);
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr hWnd);
  public struct POINT { public int X; public int Y; }
}
"@;
$p = Get-Process -Id ([int]$env:QINGLUO_ARG0) -ErrorAction SilentlyContinue;
if ($null -eq $p -or $p.MainWindowHandle -eq 0) { 'NOWINDOW'; exit 0 }
$h = $p.MainWindowHandle;
"#;

fn win32(script: &str, args: &[&str]) -> PlatformResult<String> { run_ps(&format!("{WIN32_PRELUDE}{script}"), args) }

fn vk_for(k: &str) -> Option<u32> {
    let k = k.to_ascii_lowercase();
    Some(match k.as_str() {
        "enter" | "return" => 0x0D, "tab" => 0x09, "esc" | "escape" => 0x1B, "space" => 0x20, "backspace" => 0x08, "delete" => 0x2E,
        "left" => 0x25, "up" => 0x26, "right" => 0x27, "down" => 0x28, "home" => 0x24, "end" => 0x23, "pageup" => 0x21, "pagedown" => 0x22,
        "ctrl" | "control" => 0x11, "shift" => 0x10, "alt" | "option" => 0x12, "cmd" | "win" | "meta" | "super" => 0x5B,
        "f1" => 0x70, "f2" => 0x71, "f3" => 0x72, "f4" => 0x73, "f5" => 0x74, "f6" => 0x75, "f7" => 0x76, "f8" => 0x77, "f9" => 0x78, "f10" => 0x79, "f11" => 0x7A, "f12" => 0x7B,
        s if s.chars().count() == 1 => { let c = s.chars().next().unwrap().to_ascii_uppercase(); c as u32 }
        _ => return None,
    })
}

pub fn background_key(keys: &[String], target: &AppTarget) -> PlatformResult<()> {
    common::mark_agent_action();
    let codes: Vec<u32> = keys.iter().filter_map(|k| vk_for(k)).collect();
    if codes.is_empty() { return Err(PlatformError::new("后台模式不支持这组按键，请切换到接管模式。")); }
    let list = codes.iter().map(|c| c.to_string()).collect::<Vec<_>>().join(",");
    let script = format!("$codes = @({list}); foreach ($c in $codes) {{ [void][QlWin]::PostMessage($h, 0x0100, [IntPtr]$c, [IntPtr]0); Start-Sleep -Milliseconds 20; [void][QlWin]::PostMessage($h, 0x0101, [IntPtr]$c, [IntPtr]0) }}; 'OK'");
    let res = win32(&script, &[&target.pid.to_string()])?;
    if res.trim() == "NOWINDOW" { return Err(PlatformError::new(format!("没有找到「{}」的窗口，无法在后台按键。", target.app_name))); }
    Ok(())
}

pub fn background_paste(pid: u32, text: &str) -> PlatformResult<()> {
    let old = common::clipboard_get().ok();
    common::clipboard_set(text)?;
    let script = "[void][QlWin]::PostMessage($h, 0x0302, [IntPtr]0, [IntPtr]0); Start-Sleep -Milliseconds 150; 'OK'";
    let res = win32(script, &[&pid.to_string()]);
    std::thread::sleep(std::time::Duration::from_millis(150));
    if let Some(old) = old {
        if common::clipboard_get().ok().as_deref() == Some(text) { let _ = common::clipboard_set(&old); }
    }
    match res?.trim() {
        "OK" => Ok(()),
        _ => Err(PlatformError::new("目标窗口不可用，无法粘贴文本。")),
    }
}

pub fn type_text(text: &str, mode: InputMode, target: Option<&AppTarget>) -> PlatformResult<()> {
    match mode {
        InputMode::DryRun => Ok(()),
        InputMode::Drive => common::type_text_drive(text),
        InputMode::Background => {
            let t = target.ok_or_else(|| PlatformError::new("后台模式需要目标应用"))?;
            background_paste(t.pid, text)
        }
    }
}

pub fn click_at(x: i32, y: i32, button: MouseButton, count: u8, mode: InputMode, target: Option<&AppTarget>) -> PlatformResult<()> {
    match mode {
        InputMode::DryRun => Ok(()),
        InputMode::Drive => common::drive(&DriveAction::Click { x, y, button, count }),
        InputMode::Background => {
            common::mark_agent_action();
            let t = target.ok_or_else(|| PlatformError::new("后台模式需要目标应用"))?;
            let (down, up, wp) = match button { MouseButton::Left => (0x0201u32, 0x0202u32, 0x0001u32), MouseButton::Right => (0x0204, 0x0205, 0x0002), MouseButton::Middle => (0x0207, 0x0208, 0x0010) };
            let script = format!("$pt = New-Object QlWin+POINT; $pt.X = {x}; $pt.Y = {y}; [void][QlWin]::ScreenToClient($h, [ref]$pt); $lp = [IntPtr](($pt.Y -shl 16) -bor ($pt.X -band 0xFFFF)); for ($i=0; $i -lt {n}; $i++) {{ [void][QlWin]::PostMessage($h, {down}, [IntPtr]{wp}, $lp); Start-Sleep -Milliseconds 20; [void][QlWin]::PostMessage($h, {up}, [IntPtr]0, $lp); Start-Sleep -Milliseconds 40 }}; 'OK'", n = count.max(1));
            let res = win32(&script, &[&t.pid.to_string()])?;
            if res.trim() == "NOWINDOW" { return Err(PlatformError::new(format!("没有找到「{}」的窗口。", t.app_name))); }
            Ok(())
        }
    }
}

pub fn scroll_at(_x: i32, _y: i32, dx: i32, dy: i32, mode: InputMode, target: Option<&AppTarget>) -> PlatformResult<()> {
    match mode {
        InputMode::DryRun => Ok(()),
        InputMode::Drive => {
            let (cx, cy) = common::cursor_position().unwrap_or((0, 0));
            common::drive(&DriveAction::Scroll { x: cx, y: cy, dx, dy })
        }
        InputMode::Background => {
            common::mark_agent_action();
            let t = target.ok_or_else(|| PlatformError::new("后台模式需要目标应用"))?;
            // WM_MOUSEWHEEL: wheel delta in wParam high word (120 per notch, negative scrolls down in content).
            let notches = ((dy.abs() as f64) / 120.0).ceil().max(1.0) as i32 * if dy >= 0 { -120 } else { 120 };
            let wp = ((notches as u32 & 0xFFFF) << 16) as i64;
            let script = format!("[void][QlWin]::PostMessage($h, 0x020A, [IntPtr]{wp}, [IntPtr]0); 'OK'");
            let _ = dx;
            let res = win32(&script, &[&t.pid.to_string()])?;
            if res.trim() == "NOWINDOW" { return Err(PlatformError::new(format!("没有找到「{}」的窗口。", t.app_name))); }
            Ok(())
        }
    }
}

pub fn permissions() -> Permissions {
    let mut notes = Vec::new();
    notes.push("Windows 下以管理员身份运行的窗口（UAC 提权）无法被自动操作".to_string());
    Permissions { screen: true, accessibility: true, input_monitoring: true, microphone: true, notes }
}

pub fn open_permission_settings(_kind: PermissionKind) -> PlatformResult<()> { Ok(()) }
pub fn request_permission(kind: PermissionKind) -> PlatformResult<()> { open_permission_settings(kind) }

const WIN_ALIASES: &[(&str, &[&str])] = &[
    ("微信", &["WeChat.exe", "Weixin.exe", "微信.exe"]), ("QQ", &["QQ.exe", "QQNT.exe"]), ("钉钉", &["DingTalk.exe"]), ("飞书", &["Feishu.exe", "Lark.exe"]), ("企业微信", &["WXWork.exe"]),
    ("WPS Office", &["wps.exe"]), ("网易云音乐", &["cloudmusic.exe"]), ("QQ音乐", &["QQMusic.exe"]), ("百度网盘", &["BaiduNetdisk.exe"]), ("高德地图", &["AMap.exe"]), ("百度地图", &["BaiduMap.exe"]),
    ("哔哩哔哩", &["bilibili.exe"]), ("抖音", &["douyin.exe"]), ("小红书", &["Xiaohongshu.exe"]), ("淘宝", &["Taobao.exe"]), ("京东", &["JD.exe"]), ("拼多多", &["Pinduoduo.exe"]),
    ("支付宝", &["Alipay.exe"]), ("铁路12306", &["12306.exe"]), ("滴滴出行", &["Didi.exe"]), ("美团", &["Meituan.exe"]), ("夸克", &["Quark.exe"]), ("计算器", &["calc.exe"]), ("记事本", &["notepad.exe"]),
    ("画图", &["mspaint.exe"]), ("系统设置", &["SystemSettings.exe", "control.exe"]), ("默认浏览器", &["msedge.exe", "chrome.exe"]), ("默认邮件", &["outlook.exe"]),
];

fn candidates(t: &str) -> Vec<String> {
    if let Some((_, list)) = WIN_ALIASES.iter().find(|(k, _)| *k == t) { list.iter().map(|s| s.to_string()).collect() } else { vec![t.to_string()] }
}

pub fn open_target(target: &str, background: bool) -> PlatformResult<OpenedTarget> {
    let t = target.trim();
    let low = t.to_ascii_lowercase();
    if low.starts_with("http://") || low.starts_with("https://") || low.starts_with("mailto:") {
        Command::new("cmd").args(["/C", "start", "", t]).spawn().map_err(|e| PlatformError::new(format!("无法打开 {}：{e}", trunc(t, 40))))?;
        return Ok(OpenedTarget { kind: "url".into(), detail: format!("已在默认应用中打开 {}", trunc(t, 40)) });
    }
    if Path::new(t).exists() {
        Command::new("explorer").arg(t).spawn().map_err(|e| PlatformError::new(format!("无法打开文件夹：{e}")))?;
        return Ok(OpenedTarget { kind: "folder".into(), detail: format!("已打开 {}", trunc(t, 40)) });
    }
    for exe in candidates(t) {
        // `start` resolves executables on PATH and App Paths; if the exe is missing it fails quietly.
        let status = Command::new("cmd").args(["/C", "start", "", &exe]).spawn();
        if status.is_ok() {
            let _ = background;
            return Ok(OpenedTarget { kind: "app".into(), detail: format!("已打开「{t}」") });
        }
    }
    Err(PlatformError::new(format!("没有找到应用「{t}」。请确认已安装，或在「打开」后面直接写网址或文件夹路径。")))
}

fn trunc(s: &str, n: usize) -> String { if s.chars().count() <= n { s.to_string() } else { format!("{}…", s.chars().take(n).collect::<String>()) } }
