use std::{fs, path::Path};

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    #[cfg(windows)]
    {
        let icon = Path::new("assets/rustcapture.ico");
        fs::create_dir_all(icon.parent().unwrap()).expect("create icon directory");
        fs::write(icon, make_icon()).expect("write RustCapture icon");
        winresource::WindowsResource::new()
            .set_icon(icon.to_str().unwrap())
            .set("FileDescription", "RustCapture screen and game recorder")
            .set("ProductName", "RustCapture")
            .compile()
            .expect("embed RustCapture Windows icon");
    }
}

#[cfg(windows)]
fn make_icon() -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    let size = 40 + 64 * 64 * 4 + 64 * 8;
    out.extend_from_slice(&[64, 64, 0, 0]);
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&32u16.to_le_bytes());
    out.extend_from_slice(&(size as u32).to_le_bytes());
    out.extend_from_slice(&22u32.to_le_bytes());
    let mut dib = Vec::with_capacity(size);
    dib.extend_from_slice(&40u32.to_le_bytes());
    dib.extend_from_slice(&64i32.to_le_bytes());
    dib.extend_from_slice(&128i32.to_le_bytes());
    dib.extend_from_slice(&1u16.to_le_bytes());
    dib.extend_from_slice(&32u16.to_le_bytes());
    dib.extend_from_slice(&0u32.to_le_bytes());
    dib.extend_from_slice(&((64 * 64 * 4) as u32).to_le_bytes());
    dib.extend_from_slice(&2835i32.to_le_bytes());
    dib.extend_from_slice(&2835i32.to_le_bytes());
    dib.extend_from_slice(&0u32.to_le_bytes());
    dib.extend_from_slice(&0u32.to_le_bytes());
    for y in (0..64).rev() {
        for x in 0..64 {
            let dx = x as i32 - 32;
            let dy = y as i32 - 32;
            let mut c = if (5..59).contains(&x) && (5..59).contains(&y) { [25u8,31,45,255] } else { [0,0,0,0] };
            if (13..51).contains(&x) && (15..47).contains(&y) { c = [218,228,239,255]; }
            if (18..46).contains(&x) && (20..42).contains(&y) { c = [47,126,202,255]; }
            if dx*dx + dy*dy <= 64 { c = [74,82,244,255]; }
            dib.extend_from_slice(&c);
        }
    }
    dib.resize(size, 0);
    out.extend_from_slice(&dib);
    out
}
