//! Pieces shared by every Helm app.
//!
//! Thumbnails are served at http://thumb.localhost/?p=<path>&s=<px>. They come from
//! the Windows shell's own thumbnail cache, so images, videos and app icons all
//! arrive through one call.

use std::ffi::c_void;
use std::sync::OnceLock;
use tauri::http::{Request, Response};
use tauri::UriSchemeResponder;
use windows::core::HSTRING;
use windows::Win32::Foundation::SIZE;
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, DeleteDC, DeleteObject, GetDIBits, GetObjectW, BITMAP, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, HGDIOBJ,
};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
use windows::Win32::UI::Shell::{IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF_BIGGERSIZEOK, SIIGBF_RESIZETOFIT};

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}
fn thumb_pool() -> &'static rayon::ThreadPool {
    static POOL: OnceLock<rayon::ThreadPool> = OnceLock::new();
    POOL.get_or_init(|| {
        rayon::ThreadPoolBuilder::new()
            .num_threads(4)
            .thread_name(|i| format!("helm-thumb-{i}"))
            .start_handler(|_| unsafe {
                let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            })
            .build()
            .unwrap()
    })
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hex = |b: u8| (b as char).to_digit(16);
            if let (Some(hi), Some(lo)) = (hex(bytes[i + 1]), hex(bytes[i + 2])) {
                out.push((hi * 16 + lo) as u8);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

unsafe fn shell_image(path: &str, px: i32) -> Result<(Vec<u8>, u32, u32), String> {
    let factory: IShellItemImageFactory = SHCreateItemFromParsingName(&HSTRING::from(path), None).map_err(err)?;
    let hbmp = factory.GetImage(SIZE { cx: px, cy: px }, SIIGBF_RESIZETOFIT | SIIGBF_BIGGERSIZEOK).map_err(err)?;
    let obj = HGDIOBJ(hbmp.0);

    let mut bm = BITMAP::default();
    GetObjectW(obj, std::mem::size_of::<BITMAP>() as i32, Some(&mut bm as *mut _ as *mut c_void));
    let (w, h) = (bm.bmWidth.max(0) as u32, bm.bmHeight.max(0) as u32);
    if w == 0 || h == 0 {
        let _ = DeleteObject(obj);
        return Err("empty image".into());
    }

    let mut info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w as i32,
            biHeight: -(h as i32), // top-down
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default()
        },
        ..Default::default()
    };
    // The size was asked for, but the answer is Windows': don't trust it to be small.
    let Some(bytes) = (w as usize).checked_mul(h as usize).and_then(|n| n.checked_mul(4)).filter(|n| *n <= 64 << 20) else {
        let _ = DeleteObject(obj);
        return Err("image too large".into());
    };
    let mut px_buf = vec![0u8; bytes];
    let dc = CreateCompatibleDC(None);
    let lines = GetDIBits(dc, hbmp, 0, h, Some(px_buf.as_mut_ptr() as *mut c_void), &mut info, DIB_RGB_COLORS);
    let _ = DeleteDC(dc);
    let _ = DeleteObject(obj);
    if lines == 0 {
        return Err("couldn't read image".into());
    }

    // BGRA with premultiplied alpha -> straight RGBA. Images without an alpha
    // channel come back with alpha 0 everywhere, which means "opaque".
    let opaque = px_buf.as_chunks::<4>().0.iter().all(|p| p[3] == 0);
    for p in px_buf.as_chunks_mut::<4>().0 {
        p.swap(0, 2);
        if opaque {
            p[3] = 255;
        } else if p[3] != 0 && p[3] != 255 {
            let a = p[3] as u32;
            for c in &mut p[..3] {
                *c = ((*c as u32 * 255) / a).min(255) as u8;
            }
        }
    }
    Ok((px_buf, w, h))
}

fn encode_png(rgba: &[u8], w: u32, h: u32) -> Result<Vec<u8>, String> {
    let mut out = Vec::with_capacity(rgba.len() / 4);
    {
        let mut enc = png::Encoder::new(&mut out, w, h);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        enc.set_compression(png::Compression::Fast);
        let mut writer = enc.write_header().map_err(err)?;
        writer.write_image_data(rgba).map_err(err)?;
    }
    Ok(out)
}

pub fn thumb_protocol(request: Request<Vec<u8>>, responder: UriSchemeResponder) {
    let query = request.uri().query().unwrap_or("").to_string();
    thumb_pool().spawn(move || {
        let (mut path, mut size) = (String::new(), 96i32);
        for pair in query.split('&') {
            match pair.split_once('=') {
                Some(("p", v)) => path = percent_decode(v),
                Some(("s", v)) => size = v.parse().unwrap_or(96).clamp(16, 512),
                _ => {}
            }
        }
        // Only files on this PC's own drives. A network path would make Windows reach out to
        // another machine, with this user's sign-in, just to draw an icon.
        let local = path.as_bytes().get(1) == Some(&b':') && !path.starts_with("\\\\");
        let image = if local { unsafe { shell_image(&path, size) } } else { Err("not a local file".into()) };
        let png = image.and_then(|(px, w, h)| encode_png(&px, w, h));
        let response = match png {
            Ok(bytes) => Response::builder()
                .header("Content-Type", "image/png")
                .header("Cache-Control", "max-age=86400")
                .header("Access-Control-Allow-Origin", "*")
                .body(bytes),
            Err(_) => Response::builder().status(404).body(Vec::new()),
        };
        if let Ok(response) = response {
            responder.respond(response);
        }
    });
}
