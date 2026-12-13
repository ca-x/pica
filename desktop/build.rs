#[cfg(windows)]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    use image::codecs::ico::{IcoEncoder, IcoFrame};
    println!("cargo:rerun-if-changed=pica.png");
    let path = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap()).join("pica.ico");
    let logo = image::open("pica.png")?;
    let mut frames = Vec::new();
    for size in [16, 20, 24, 32, 40, 48, 64, 128, 256] {
        let pixels = logo
            .resize_exact(size, size, image::imageops::FilterType::Lanczos3)
            .into_rgba8();
        frames.push(IcoFrame::as_png(
            &pixels,
            size,
            size,
            image::ExtendedColorType::Rgba8,
        )?);
    }
    IcoEncoder::new(std::fs::File::create(&path)?).encode_images(&frames)?;
    winresource::WindowsResource::new()
        .set_icon(path.to_str().ok_or("Invalid icon path")?)
        .compile()?;
    Ok(())
}

#[cfg(not(windows))]
fn main() {}
