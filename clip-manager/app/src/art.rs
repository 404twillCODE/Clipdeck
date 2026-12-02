use super::*;
use base64::Engine;
#[cfg(windows)]
use std::os::windows::ffi::OsStrExt;
#[cfg(windows)]
use windows_sys::Win32::{
    Graphics::Gdi::*,
    UI::{
        Shell::ExtractIconExW,
        WindowsAndMessaging::{DestroyIcon, GetIconInfo, ICONINFO},
    },
};
fn cache(data: &Path, name: &str) -> PathBuf {
    data.join("game-art")
        .join(format!("{}.png", blake3::hash(name.as_bytes()).to_hex()))
}
pub fn remember(data: &Path, game: &str) {
    let file = cache(data, game);
    if file.exists() {
        return;
    }
    let Some(exe) = clip_core::games::program_of(game) else {
        return;
    };
    // The app's own icon, as Finder shows it.
    #[cfg(target_os = "macos")]
    if let Some(img) = mac::icon(&exe) {
        if let Some(parent) = file.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let _ = img.save(&file);
    }
    // Linux program files carry no icon to take; the game's art is added by hand instead.
    #[cfg(target_os = "linux")]
    let _ = (&exe, &file);
    #[cfg(windows)]
    {
        let wide: Vec<u16> = exe.as_os_str().encode_wide().chain(Some(0)).collect();
        unsafe {
            let mut icon = std::ptr::null_mut();
            if ExtractIconExW(wide.as_ptr(), 0, &mut icon, std::ptr::null_mut(), 1) != 1
                || icon.is_null()
            {
                return;
            }
            let mut info: ICONINFO = std::mem::zeroed();
            if GetIconInfo(icon, &mut info) != 0 {
                if let Some(img) = bitmap(info.hbmColor) {
                    if let Some(parent) = file.parent() {
                        let _ = fs::create_dir_all(parent);
                    }
                    let _ = img.save(&file);
                }
                DeleteObject(info.hbmColor);
                DeleteObject(info.hbmMask);
            }
            DestroyIcon(icon);
        }
    }
}
#[cfg(windows)]
unsafe fn bitmap(handle: HBITMAP) -> Option<image::RgbaImage> {
    let mut bm: BITMAP = std::mem::zeroed();
    if handle.is_null()
        || GetObjectW(
            handle,
            std::mem::size_of::<BITMAP>() as i32,
            (&mut bm as *mut BITMAP).cast(),
        ) == 0
    {
        return None;
    }
    let (w, h) = (bm.bmWidth, bm.bmHeight);
    if !(1..=256).contains(&w) || !(1..=256).contains(&h) {
        return None;
    }
    let mut info: BITMAPINFO = std::mem::zeroed();
    info.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
    info.bmiHeader.biWidth = w;
    info.bmiHeader.biHeight = -h;
    info.bmiHeader.biPlanes = 1;
    info.bmiHeader.biBitCount = 32;
    let mut bytes = vec![0u8; (w * h * 4) as usize];
    let dc = CreateCompatibleDC(std::ptr::null_mut());
    if dc.is_null() {
        return None;
    }
    let rows = GetDIBits(
        dc,
        handle,
        0,
        h as u32,
        bytes.as_mut_ptr().cast(),
        &mut info,
        DIB_RGB_COLORS,
    );
    DeleteDC(dc);
    if rows != h {
        return None;
    }
    for pixel in bytes.chunks_exact_mut(4) {
        pixel.swap(0, 2);
    }
    image::RgbaImage::from_raw(w as u32, h as u32, bytes)
}
#[tauri::command]
pub fn game_icon(state: State<Session>, game: String) -> Option<String> {
    let bytes = fs::read(cache(&state.data, &game)).ok()?;
    Some(format!(
        "data:image/png;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(bytes)
    ))
}
