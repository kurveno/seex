use std::fs;
use std::path::PathBuf;

fn render_png(tree: &resvg::usvg::Tree, size: u32) -> Vec<u8> {
    let mut pixmap =
        resvg::tiny_skia::Pixmap::new(size, size).expect("failed to allocate seex logo raster");
    // seex.svg uses a 1024 x 1024 viewBox. Keep the source coordinate system
    // explicit so the whole mark is rendered into every generated icon size.
    let scale = size as f32 / 1024.0;
    resvg::render(
        tree,
        resvg::tiny_skia::Transform::from_scale(scale, scale),
        &mut pixmap.as_mut(),
    );
    pixmap.encode_png().expect("failed to encode seex PNG logo")
}

fn main() {
    println!("cargo:rerun-if-changed=assets/icons/seex.svg");

    let svg = fs::read_to_string("assets/icons/seex.svg").expect("failed to read seex SVG logo");
    let options = resvg::usvg::Options::default();
    let resolvers = resvg::usvg::Resolvers::default();
    let tree = resvg::usvg::Tree::from_str(&svg, &options, &resolvers)
        .expect("failed to parse seex SVG logo");
    let png = render_png(&tree, 256);
    let out_dir = PathBuf::from(std::env::var_os("OUT_DIR").expect("OUT_DIR is required"));
    let png_path = out_dir.join("seex.png");
    fs::write(&png_path, &png).expect("failed to write seex PNG logo");

    #[cfg(target_os = "macos")]
    write_macos_icns(&tree, &out_dir);

    #[cfg(windows)]
    {
        let images = [16u32, 32, 48, 256]
            .into_iter()
            .map(|size| (size, render_png(&tree, size)))
            .collect::<Vec<_>>();
        let header_size = 6 + images.len() * 16;
        let payload_size = images.iter().map(|(_, data)| data.len()).sum::<usize>();
        let mut ico = Vec::with_capacity(header_size + payload_size);
        ico.extend_from_slice(&0u16.to_le_bytes());
        ico.extend_from_slice(&1u16.to_le_bytes());
        ico.extend_from_slice(&(images.len() as u16).to_le_bytes());
        let mut offset = header_size as u32;
        for (size, data) in &images {
            let dimension = if *size >= 256 { 0 } else { *size as u8 };
            ico.extend_from_slice(&[dimension, dimension, 0, 0]);
            ico.extend_from_slice(&1u16.to_le_bytes());
            ico.extend_from_slice(&32u16.to_le_bytes());
            ico.extend_from_slice(&(data.len() as u32).to_le_bytes());
            ico.extend_from_slice(&offset.to_le_bytes());
            offset += data.len() as u32;
        }
        for (_, data) in &images {
            ico.extend_from_slice(data);
        }
        let ico_path = out_dir.join("seex.ico");
        fs::write(&ico_path, ico).expect("failed to write seex ICO logo");

        let mut resource = winresource::WindowsResource::new();
        resource.set_icon(ico_path.to_str().expect("ICO path must be valid UTF-8"));
        resource
            .compile()
            .expect("failed to embed Windows application icon");
    }
}

/// Renders the SVG at every size a macOS app icon needs and lets `iconutil`
/// pack them into the `.icns` the app bundle refers to.
#[cfg(target_os = "macos")]
fn write_macos_icns(tree: &resvg::usvg::Tree, out_dir: &std::path::Path) {
    let iconset = out_dir.join("seex.iconset");
    let _ = fs::remove_dir_all(&iconset);
    fs::create_dir_all(&iconset).expect("failed to create the macOS iconset directory");
    for (name, size) in [
        ("icon_16x16.png", 16),
        ("icon_16x16@2x.png", 32),
        ("icon_32x32.png", 32),
        ("icon_32x32@2x.png", 64),
        ("icon_128x128.png", 128),
        ("icon_128x128@2x.png", 256),
        ("icon_256x256.png", 256),
        ("icon_256x256@2x.png", 512),
        ("icon_512x512.png", 512),
        ("icon_512x512@2x.png", 1024),
    ] {
        fs::write(iconset.join(name), render_png(tree, size))
            .expect("failed to write a macOS icon image");
    }
    let icns_path = out_dir.join("seex.icns");
    let status = std::process::Command::new("iconutil")
        .arg("-c")
        .arg("icns")
        .arg(&iconset)
        .arg("-o")
        .arg(&icns_path)
        .status()
        .expect("failed to run iconutil for the macOS app icon");
    if !status.success() {
        println!(
            "cargo:warning=iconutil rejected the generated iconset; packing its PNGs directly"
        );
        write_icns_from_pngs(&iconset, &icns_path).expect("failed to pack the macOS app icon PNGs");
    }
    let _ = fs::remove_dir_all(&iconset);
}

/// Pack PNG-backed ICNS chunks when `iconutil` is unavailable or rejects the
/// iconset. This keeps release builds usable on macOS hosts where `iconutil`
/// fails validation even though the generated PNGs are valid.
#[cfg(target_os = "macos")]
fn write_icns_from_pngs(
    iconset: &std::path::Path,
    icns_path: &std::path::Path,
) -> std::io::Result<()> {
    let icons = [
        (*b"icp4", "icon_16x16.png"),
        (*b"icp5", "icon_32x32.png"),
        (*b"icp6", "icon_32x32@2x.png"),
        (*b"ic07", "icon_128x128.png"),
        (*b"ic08", "icon_256x256.png"),
        (*b"ic09", "icon_512x512.png"),
        (*b"ic10", "icon_512x512@2x.png"),
    ];
    let mut chunks = Vec::new();
    for (kind, name) in icons {
        let png = fs::read(iconset.join(name))?;
        let chunk_size = u32::try_from(png.len() + 8)
            .expect("macOS icon PNG chunk is too large")
            .to_be_bytes();
        chunks.extend_from_slice(&kind);
        chunks.extend_from_slice(&chunk_size);
        chunks.extend_from_slice(&png);
    }

    let total_size = u32::try_from(chunks.len() + 8)
        .expect("macOS icon is too large")
        .to_be_bytes();
    let mut icns = Vec::with_capacity(chunks.len() + 8);
    icns.extend_from_slice(b"icns");
    icns.extend_from_slice(&total_size);
    icns.extend_from_slice(&chunks);
    fs::write(icns_path, icns)
}
