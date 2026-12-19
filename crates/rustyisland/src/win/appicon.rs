//! The icon of the program that plays or notifies: a packaged app's logo, or the icon of its running `.exe`.

use std::sync::Arc;

use windows::ApplicationModel::AppInfo;
use windows::Foundation::Size;
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::Graphics::Gdi::{
    BITMAP, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, CreateCompatibleDC, DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDIBits, GetObjectW,
};
use windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_NORMAL;
use windows::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS};
use windows::Win32::System::Threading::{OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW};
use windows::Win32::UI::Shell::{SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON, SHGetFileInfoW};
use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, GetIconInfo, HICON, ICONINFO};
use windows::core::{HSTRING, PWSTR};

use super::image::{Raw, decode, read_stream};

/// By Windows' name for the program (an AppUserModelID such as `Spotify.exe`, `Chrome`, `Microsoft.ZuneMusic_8wekyb3d8bbwe!App`).
pub fn for_app(id: &str) -> Option<Arc<Raw>> {
    packaged(id).or_else(|| from_exe(id))
}

fn packaged(id: &str) -> Option<Arc<Raw>> {
    let info = AppInfo::GetFromAppUserModelId(&HSTRING::from(id)).ok()?;
    let logo = info.DisplayInfo().ok()?.GetLogo(Size { Width: 64.0, Height: 64.0 }).ok()?;
    decode(&read_stream(&logo)?, 96)
}

/// The path of a running program called `<name>.exe`.
fn exe_path(name: &str) -> Option<String> {
    let want = format!("{}.exe", name.trim_end_matches(".exe")).to_lowercase();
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
        let r = SHGetFileInfoW(&HSTRING::from(path), FILE_ATTRIBUTE_NORMAL, Some(&mut info), size_of::<SHFILEINFOW>() as u32, SHGFI_ICON | SHGFI_LARGEICON);
        if r == 0 || info.hIcon.is_invalid() {
            return None;
        }
        let raw = icon_pixels(info.hIcon);
        let _ = DestroyIcon(info.hIcon);
        raw
    }
}

unsafe fn icon_pixels(icon: HICON) -> Option<Arc<Raw>> {
    unsafe {
        let mut ii = ICONINFO::default();
        GetIconInfo(icon, &mut ii).ok()?;
        let mut bm = BITMAP::default();
        let ok = GetObjectW(ii.hbmColor.into(), size_of::<BITMAP>() as i32, Some(&mut bm as *mut _ as *mut _)) != 0;
        let out = if ok && bm.bmWidth > 0 && bm.bmHeight > 0 {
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
            let lines = GetDIBits(dc, ii.hbmColor, 0, h as u32, Some(bgra.as_mut_ptr() as *mut _), &mut bmi, DIB_RGB_COLORS);
            let _ = DeleteDC(dc);
            // icons without an alpha channel come with zeros there: make them opaque
            if lines != 0 {
                if bgra.chunks_exact(4).all(|p| p[3] == 0) {
                    for p in bgra.chunks_exact_mut(4) {
                        p[3] = 255;
                    }
                }
                Some(Arc::new(Raw { w: w as u32, h: h as u32, bgra }))
            } else {
                None
            }
        } else {
            None
        };
        let _ = DeleteObject(ii.hbmColor.into());
        let _ = DeleteObject(ii.hbmMask.into());
        out
    }
}
