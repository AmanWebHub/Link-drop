//! Build script for DropLink.
//!
//! Wraps `icon.png` (at the project root) into a Windows .ico resource and
//! embeds it into the executable. main.rs loads it via LoadIconW(hInstance, 1).

use std::env;
use std::fs;
use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-changed=icon.png");
    println!("cargo:rerun-if-changed=build.rs");

    if !cfg!(target_os = "windows") {
        return;
    }

    let png = match fs::read("icon.png") {
        Ok(data) => data,
        Err(_) => {
            println!("cargo:warning=icon.png not found at project root; using default icon");
            return;
        }
    };

    let (width, height) = match png_dimensions(&png) {
        Some(size) => size,
        None => {
            println!("cargo:warning=icon.png is not a valid PNG; using default icon");
            return;
        }
    };

    let entry_w: u8 = if width >= 256 { 0 } else { width as u8 };
    let entry_h: u8 = if height >= 256 { 0 } else { height as u8 };

    let mut ico: Vec<u8> = Vec::with_capacity(22 + png.len());
    ico.extend_from_slice(&0u16.to_le_bytes()); // reserved
    ico.extend_from_slice(&1u16.to_le_bytes()); // type = icon
    ico.extend_from_slice(&1u16.to_le_bytes()); // image count
    ico.push(entry_w);
    ico.push(entry_h);
    ico.push(0); // palette size
    ico.push(0); // reserved
    ico.extend_from_slice(&1u16.to_le_bytes()); // color planes
    ico.extend_from_slice(&32u16.to_le_bytes()); // bits per pixel
    ico.extend_from_slice(&(png.len() as u32).to_le_bytes());
    ico.extend_from_slice(&22u32.to_le_bytes()); // payload offset
    ico.extend_from_slice(&png);

    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR not set"));
    let ico_path = out_dir.join("droplink.ico");
    if let Err(error) = fs::write(&ico_path, &ico) {
        println!("cargo:warning=failed to write temporary .ico: {error}");
        return;
    }

    let mut res = winres::WindowsResource::new();
    res.set_icon(ico_path.to_str().expect("ico path must be UTF-8"));
    res.set("FileDescription", "DropLink - Direct File Downloader");
    res.set("ProductName", "DropLink");
    res.set("InternalName", "droplink");
    res.set("OriginalFilename", "droplink.exe");
    res.set("FileVersion", "1.0.0.0");
    res.set("ProductVersion", "1.0.0.0");

    if let Err(error) = res.compile() {
        println!("cargo:warning=winres failed to compile resources: {error}");
    }
}

fn png_dimensions(data: &[u8]) -> Option<(u32, u32)> {
    if data.len() < 24 {
        return None;
    }
    if &data[0..8] != b"\x89PNG\r\n\x1a\n" {
        return None;
    }
    if &data[12..16] != b"IHDR" {
        return None;
    }
    let width = u32::from_be_bytes([data[16], data[17], data[18], data[19]]);
    let height = u32::from_be_bytes([data[20], data[21], data[22], data[23]]);
    Some((width, height))
}