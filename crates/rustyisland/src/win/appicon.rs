//! The icon and window activation of the program that plays or notifies:
//! packaged app logo, `shell:AppsFolder` icon, or running `.exe` icon;
//! and clicking the cover art brings that player window to the front (or launches it).

use std::sync::Arc;

use windows::ApplicationModel::AppInfo;
use windows::Foundation::Size;
use windows::Win32::Foundation::{CloseHandle, ERROR_SUCCESS, HWND, LPARAM, SIZE};
use windows::Win32::Graphics::Gdi::{
    BITMAP, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, CreateCompatibleDC, DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDIBits,
    GetObjectW, HBITMAP,
};
use windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_NORMAL;
use windows::Win32::Storage::Packaging::Appx::GetApplicationUserModelId;
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance, IBindCtx};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows::Win32::UI::Shell::{
    AO_NONE, ApplicationActivationManager, IApplicationActivationManager, IShellItemImageFactory, SHCreateItemFromParsingName,
    SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON, SHGetFileInfoW, SIIGBF_BIGGERSIZEOK, SIIGBF_ICONONLY, ShellExecuteW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    BringWindowToTop, DestroyIcon, EnumChildWindows, EnumWindows, GW_OWNER, GWL_EXSTYLE, GetIconInfo, GetWindow,
    GetWindowLongPtrW, GetWindowThreadProcessId, HICON, ICONINFO, IsIconic, IsWindowVisible, SW_RESTORE, SW_SHOWNORMAL,
    SetForegroundWindow, ShowWindow, WS_EX_TOOLWINDOW,
};
use windows::core::{BOOL, HSTRING, PCWSTR, PWSTR, w};

use super::image::{Raw, decode, has_visible_pixels, read_stream};

/// By Windows' name for the program (an AppUserModelID such as `Spotify.exe`, `Chrome`, `Microsoft.ZuneMusic_8wekyb3d8bbwe!App`).
pub fn for_app(id: &str) -> Option<Arc<Raw>> {
    packaged(id).or_else(|| shell_icon(id)).or_else(|| from_exe(id))
}

/// Readable fallback app name derived from an AUMID when `DisplayName()` is empty or an unresolved resource string.
pub fn app_display_fallback(aumid: &str) -> String {
    let tail = aumid.rsplit(['\\', '/']).next().unwrap_or(aumid);
    let head = tail.split('!').next().unwrap_or(tail);
    let base = head.split('_').next().unwrap_or(head);
    let clean = base.strip_suffix(".exe").or_else(|| base.strip_suffix(".EXE")).unwrap_or(base);
    let name = clean.rsplit('.').next().unwrap_or(clean).trim();
    if name.is_empty() { "App".to_string() } else { name.to_string() }
}

/// Normalizes an AppUserModelID or exe path down to the expected lowercase `<name>.exe` basename.
fn candidate_exe(id: &str) -> String {
    let base = id.rsplit(['\\', '/']).next().unwrap_or(id);
    let lower = base.to_lowercase();
    if lower.starts_with("chrome._crx_") || lower.starts_with("chrome.") {
        return "chrome.exe".to_string();
    }
    if lower.starts_with("msedge._crx_") || lower.starts_with("msedge.") || lower == "msedge" {
        return "msedge.exe".to_string();
    }
    if lower.starts_with("brave.") || lower == "brave" {
        return "brave.exe".to_string();
    }
    if lower.starts_with("opera.") || lower == "opera" {
        return "opera.exe".to_string();
    }
    if lower.starts_with("vivaldi.") || lower == "vivaldi" {
        return "vivaldi.exe".to_string();
    }
    if lower.starts_with("firefox.") || lower == "firefox" {
        return "firefox.exe".to_string();
    }
    let stem = lower.strip_suffix(".exe").unwrap_or(&lower);
    format!("{stem}.exe")
}

fn packaged(id: &str) -> Option<Arc<Raw>> {
    let info = AppInfo::GetFromAppUserModelId(&HSTRING::from(id)).ok()?;
    let logo = info.DisplayInfo().ok()?.GetLogo(Size { Width: 64.0, Height: 64.0 }).ok()?;
    let raw = decode(&read_stream(&logo)?, 96)?;
    has_visible_pixels(&raw).then_some(raw)
}

fn shell_icon(id: &str) -> Option<Arc<Raw>> {
    unsafe {
        let parsing = format!("shell:AppsFolder\\{id}");
        let factory: IShellItemImageFactory = SHCreateItemFromParsingName(&HSTRING::from(parsing), None::<&IBindCtx>).ok()?;
        for flags in [SIIGBF_ICONONLY, SIIGBF_BIGGERSIZEOK] {
            if let Ok(hbm) = factory.GetImage(SIZE { cx: 64, cy: 64 }, flags) {
                let out = bitmap_pixels(hbm);
                let _ = DeleteObject(hbm.into());
                if let Some(raw) = out.filter(|r| has_visible_pixels(r)) {
                    return Some(raw);
                }
            }
        }
        None
    }
}

/// The path of a running program matching `id`.
fn exe_path(id: &str) -> Option<String> {
    let want = candidate_exe(id);
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).ok()?;
        let mut entry = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut found = None;
        if Process32FirstW(snap, &mut entry).is_ok() {
            loop {
                let len = entry.szExeFile.iter().position(|c| *c == 0).unwrap_or(entry.szExeFile.len());
                if String::from_utf16_lossy(&entry.szExeFile[..len]).to_lowercase() == want {
                    if let Ok(proc) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, entry.th32ProcessID) {
                        let mut buf = [0u16; 520];
                        let mut n = buf.len() as u32;
                        if QueryFullProcessImageNameW(proc, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut n).is_ok() {
                            found = Some(String::from_utf16_lossy(&buf[..n as usize]));
                        }
                        let _ = CloseHandle(proc);
                    }
                    if found.is_some() {
                        break;
                    }
                }
                if Process32NextW(snap, &mut entry).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snap);
        found
    }
}

fn from_exe(id: &str) -> Option<Arc<Raw>> {
    let path = exe_path(id)?;
    unsafe {
        let mut info = SHFILEINFOW::default();
        let r = SHGetFileInfoW(
            &HSTRING::from(path),
            FILE_ATTRIBUTE_NORMAL,
            Some(&mut info),
            size_of::<SHFILEINFOW>() as u32,
            SHGFI_ICON | SHGFI_LARGEICON,
        );
        if r == 0 || info.hIcon.is_invalid() {
            return None;
        }
        let raw = icon_pixels(info.hIcon);
        let _ = DestroyIcon(info.hIcon);
        raw
    }
}

unsafe fn bitmap_pixels(hbm: HBITMAP) -> Option<Arc<Raw>> {
    unsafe {
        let mut bm = BITMAP::default();
        if GetObjectW(hbm.into(), size_of::<BITMAP>() as i32, Some(&mut bm as *mut _ as *mut _)) == 0 {
            return None;
        }
        if bm.bmWidth <= 0 || bm.bmHeight <= 0 {
            return None;
        }
        let (w, h) = (bm.bmWidth, bm.bmHeight);
        let mut bmi = BITMAPINFO::default();
        bmi.bmiHeader = BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            // negative: top-down rows
            biHeight: -h,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        };
        let mut bgra = vec![0u8; (w * h * 4) as usize];
        let dc = CreateCompatibleDC(None);
        let lines = GetDIBits(dc, hbm, 0, h as u32, Some(bgra.as_mut_ptr() as *mut _), &mut bmi, DIB_RGB_COLORS);
        let _ = DeleteDC(dc);
        if lines == 0 {
            return None;
        }
        // icons without an alpha channel come with zeros there: make them opaque
        if bgra.chunks_exact(4).all(|p| p[3] == 0) {
            for p in bgra.chunks_exact_mut(4) {
                p[3] = 255;
            }
        }
        Some(Arc::new(Raw { w: w as u32, h: h as u32, bgra }))
    }
}

unsafe fn icon_pixels(icon: HICON) -> Option<Arc<Raw>> {
    unsafe {
        let mut ii = ICONINFO::default();
        GetIconInfo(icon, &mut ii).ok()?;
        let out = bitmap_pixels(ii.hbmColor);
        let _ = DeleteObject(ii.hbmColor.into());
        let _ = DeleteObject(ii.hbmMask.into());
        out
    }
}

// ------------------------------------------------------------------ activation (clicking cover art)

struct FindApp {
    id_lower: String,
    want_exe: String,
    found: Option<HWND>,
}

fn process_exe_and_aumid(pid: u32) -> (Option<String>, Option<String>) {
    unsafe {
        let Ok(proc) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return (None, None) };
        let mut buf = [0u16; 520];
        let mut n = buf.len() as u32;
        let exe = if QueryFullProcessImageNameW(proc, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut n).is_ok() {
            let full = String::from_utf16_lossy(&buf[..n as usize]);
            Some(full.rsplit(['\\', '/']).next().unwrap_or(&full).to_lowercase())
        } else {
            None
        };
        let mut alen = 256u32;
        let mut abuf = vec![0u16; alen as usize];
        let aumid = if GetApplicationUserModelId(proc, &mut alen, Some(PWSTR(abuf.as_mut_ptr()))) == ERROR_SUCCESS {
            let end = abuf.iter().position(|c| *c == 0).unwrap_or(alen as usize);
            Some(String::from_utf16_lossy(&abuf[..end]).to_lowercase())
        } else {
            None
        };
        let _ = CloseHandle(proc);
        (exe, aumid)
    }
}

struct ChildMatch {
    id_lower: String,
    want_exe: String,
    matched: bool,
}

unsafe extern "system" fn check_child(hwnd: HWND, lp: LPARAM) -> BOOL {
    let ctx = unsafe { &mut *(lp.0 as *mut ChildMatch) };
    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    if pid != 0 {
        let (exe, aumid) = process_exe_and_aumid(pid);
        if aumid.as_deref() == Some(ctx.id_lower.as_str()) || exe.as_deref() == Some(ctx.want_exe.as_str()) {
            ctx.matched = true;
            return BOOL(0);
        }
    }
    BOOL(1)
}

unsafe extern "system" fn enum_top(hwnd: HWND, lp: LPARAM) -> BOOL {
    let ctx = unsafe { &mut *(lp.0 as *mut FindApp) };
    unsafe {
        if !IsWindowVisible(hwnd).as_bool() && !IsIconic(hwnd).as_bool() {
            return BOOL(1);
        }
        if GetWindow(hwnd, GW_OWNER).is_ok_and(|o| !o.0.is_null()) {
            return BOOL(1);
        }
        if (GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW.0) != 0 {
            return BOOL(1);
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == 0 {
            return BOOL(1);
        }
        let (exe, aumid) = process_exe_and_aumid(pid);
        let mut hit = aumid.as_deref() == Some(ctx.id_lower.as_str()) || exe.as_deref() == Some(ctx.want_exe.as_str());
        if !hit && exe.as_deref() == Some("applicationframehost.exe") {
            let mut cm = ChildMatch { id_lower: ctx.id_lower.clone(), want_exe: ctx.want_exe.clone(), matched: false };
            let _ = EnumChildWindows(Some(hwnd), Some(check_child), LPARAM(&mut cm as *mut _ as isize));
            hit = cm.matched;
        }
        if hit {
            ctx.found = Some(hwnd);
            return BOOL(0);
        }
    }
    BOOL(1)
}

/// Brings the music player window matching `id` to the foreground, falling back to `IApplicationActivationManager` or `ShellExecuteW`.
pub fn activate_app(id: &str) -> bool {
    let mut finder = FindApp { id_lower: id.to_lowercase(), want_exe: candidate_exe(id), found: None };
    unsafe {
        let _ = EnumWindows(Some(enum_top), LPARAM(&mut finder as *mut _ as isize));
        if let Some(hwnd) = finder.found {
            if IsIconic(hwnd).as_bool() {
                let _ = ShowWindow(hwnd, SW_RESTORE);
            }
            let _ = SetForegroundWindow(hwnd);
            let _ = BringWindowToTop(hwnd);
            return true;
        }
        // Fallback 1: packaged / AUMID activation (COM is already initialized on the media thread).
        if let Ok(mgr) = CoCreateInstance::<_, IApplicationActivationManager>(&ApplicationActivationManager, None, CLSCTX_ALL) {
            if mgr.ActivateApplication(&HSTRING::from(id), PCWSTR::null(), AO_NONE).is_ok() {
                return true;
            }
        }
        // Fallback 2: open the running exe path or shell:AppsFolder target.
        let target = exe_path(id).unwrap_or_else(|| format!("shell:AppsFolder\\{id}"));
        let r = ShellExecuteW(None, w!("open"), &HSTRING::from(target), PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL);
        r.0 as usize > 32
    }
}
