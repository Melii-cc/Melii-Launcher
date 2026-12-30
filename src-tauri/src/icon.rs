//! Pulls the icon out of a Windows .exe and saves it as a PNG.

use std::{fs::File, io::BufWriter, os::windows::ffi::OsStrExt, path::Path, ptr::null_mut};
use windows_sys::Win32::{
    Graphics::Gdi::{
        BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, DeleteObject, GetDC, GetDIBits, ReleaseDC,
    },
    UI::WindowsAndMessaging::{DestroyIcon, GetIconInfo, ICONINFO, PrivateExtractIconsW},
};

const SIZE: i32 = 256;

fn read_pixels(exe: &Path) -> Option<Vec<u8>> {
    let wide: Vec<u16> = exe.as_os_str().encode_wide().chain(Some(0)).collect();
    let mut pixels = vec![0u8; (SIZE * SIZE * 4) as usize];

    // SAFETY: every pointer passed refers to a live local, `pixels` is exactly the size
    // described by the bitmap header, and each handle acquired is released once.
    let rows = unsafe {
        let mut icon = null_mut();
        let found = PrivateExtractIconsW(wide.as_ptr(), 0, SIZE, SIZE, &mut icon, null_mut(), 1, 0);
        if found == 0 || found == u32::MAX || icon.is_null() {
            return None;
        }
        let mut info: ICONINFO = std::mem::zeroed();
        if GetIconInfo(icon, &mut info) == 0 {
            DestroyIcon(icon);
            return None;
        }
        let mut header: BITMAPINFO = std::mem::zeroed();
        header.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
        header.bmiHeader.biWidth = SIZE;
        header.bmiHeader.biHeight = -SIZE; // top-down rows
        header.bmiHeader.biPlanes = 1;
        header.bmiHeader.biBitCount = 32;

        let dc = GetDC(null_mut());
        let rows = GetDIBits(
            dc,
            info.hbmColor,
            0,
            SIZE as u32,
            pixels.as_mut_ptr().cast(),
            &mut header,
            DIB_RGB_COLORS,
        );
        ReleaseDC(null_mut(), dc);
        DeleteObject(info.hbmColor);
        DeleteObject(info.hbmMask);
        DestroyIcon(icon);
        rows
    };
    if rows == 0 {
        return None;
    }

    // Old icons carry no alpha channel at all; treat those as opaque.
    let opaque = pixels.chunks_exact(4).all(|p| p[3] == 0);
    for p in pixels.chunks_exact_mut(4) {
        p.swap(0, 2);
        if opaque {
            p[3] = 255;
        }
    }
    Some(pixels)
}

pub fn save_exe_icon(exe: &Path, target: &Path) -> Option<()> {
    let pixels = read_pixels(exe)?;
    let file = BufWriter::new(File::create(target).ok()?);
    let mut encoder = png::Encoder::new(file, SIZE as u32, SIZE as u32);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.write_header().ok()?.write_image_data(&pixels).ok()
}
