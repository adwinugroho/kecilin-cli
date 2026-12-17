use clap::Parser;
use image::codecs::png::{CompressionType, FilterType as PngFilter, PngEncoder};
use image::{DynamicImage, ImageBuffer, imageops::FilterType};
use lopdf::{Object, Stream};
use std::fs;
use std::path::{Path, PathBuf};
use zune_core::{colorspace::ColorSpace, options::DecoderOptions};
use zune_jpeg::JpegDecoder;

type AnyResult<T> = Result<T, Box<dyn std::error::Error>>;

#[derive(Parser)]
#[command(name = "kecilin", about = "Simple PDF, JPG, and PNG file compression")]
struct Cli {
    /// Input file path (PDF, JPG, or PNG)
    input: PathBuf,

    /// JPEG quality (1-100)
    #[arg(short, long, default_value_t = 60)]
    quality: u8,

    /// Max image width/height in pixels (~1800 is about 150 DPI for A4)
    #[arg(short, long, default_value_t = 1800)]
    max_dim: u32,
}

fn main() -> AnyResult<()> {
    let cli = Cli::parse();
    let input_path = &cli.input;
    let output_path = generate_output_path(input_path);

    let ext = input_path
        .extension()
        .and_then(|s| s.to_str())
        .map(|s| s.to_ascii_lowercase());

    let result = match ext.as_deref() {
        Some("jpg") | Some("jpeg") => {
            compress_jpg(input_path, &output_path, cli.quality, cli.max_dim)
        }
        Some("png") => compress_png(input_path, &output_path, cli.max_dim),
        Some("pdf") => compress_pdf(input_path, &output_path, cli.quality, cli.max_dim),
        _ => {
            eprintln!("Unsupported file format. Use PDF, JPG or PNG.");
            std::process::exit(1);
        }
    };

    match result {
        Ok(true) => {
            let a = fs::metadata(input_path)?.len();
            let b = fs::metadata(&output_path)?.len();
            println!(
                "Saved to: {} ({} KB -> {} KB)",
                output_path.display(),
                a / 1024,
                b / 1024
            );
        }
        Ok(false) => {
            let _ = fs::remove_file(&output_path);
            println!("Compressed file was not smaller, keeping original.");
        }
        Err(e) => {
            let _ = fs::remove_file(&output_path);
            return Err(e);
        }
    }
    Ok(())
}

fn generate_output_path(input: &Path) -> PathBuf {
    let stem = input.file_stem().unwrap_or_default().to_string_lossy();
    let ext = input.extension().unwrap_or_default().to_string_lossy();
    input.with_file_name(format!("{}-compressed.{}", stem, ext))
}

// ---------- image helpers ----------
#[allow(clippy::chunks_exact_to_as_chunks)]
fn decode_cmyk_jpeg(data: &[u8], inverted: bool) -> Option<DynamicImage> {
    let opts = DecoderOptions::default().jpeg_set_out_colorspace(ColorSpace::CMYK);
    let mut dec = JpegDecoder::new_with_options(data, opts); // arg order varies by version
    let px = dec.decode().ok()?;
    let info = dec.info()?;
    let (w, h) = (info.width as u32, info.height as u32);

    let mut rgb = Vec::with_capacity((w * h * 3) as usize);
    for p in px.chunks_exact(4) {
        let (c, m, y, k) = if inverted {
            (255 - p[0], 255 - p[1], 255 - p[2], 255 - p[3])
        } else {
            (p[0], p[1], p[2], p[3])
        };
        let f = |v: u8| ((255 - v as u32) * (255 - k as u32) / 255) as u8;
        rgb.extend_from_slice(&[f(c), f(m), f(y)]);
    }
    ImageBuffer::from_raw(w, h, rgb).map(DynamicImage::ImageRgb8)
}

fn encode_jpeg(img: &DynamicImage, quality: u8) -> Option<Vec<u8>> {
    let mut buf = Vec::new();
    let mut enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut buf, quality);
    enc.encode_image(img).ok()?;
    Some(buf)
}

fn shrink(img: DynamicImage, max_dim: u32) -> DynamicImage {
    if img.width().max(img.height()) > max_dim {
        img.resize(max_dim, max_dim, FilterType::Lanczos3)
    } else {
        img
    }
}

/// Normalize to 8-bit RGB or Gray and report the matching PDF color space.
fn normalize(img: DynamicImage) -> (DynamicImage, &'static [u8]) {
    if img.color().has_color() {
        (DynamicImage::ImageRgb8(img.to_rgb8()), b"DeviceRGB")
    } else {
        (DynamicImage::ImageLuma8(img.to_luma8()), b"DeviceGray")
    }
}

// ---------- JPG ----------

/// Ok(true) if output was written and is smaller, Ok(false) otherwise.
fn compress_jpg(input: &Path, output: &Path, quality: u8, max_dim: u32) -> AnyResult<bool> {
    let data = fs::read(input)?;
    let orig_size = data.len();

    // Try the normal path first; fall back to CMYK (assumed inverted, as Adobe writes them).
    let img = image::load_from_memory(&data)
        .ok()
        .or_else(|| decode_cmyk_jpeg(&data, true))
        .ok_or("could not decode image")?;

    let (img, _) = normalize(shrink(img, max_dim));
    let jpeg = encode_jpeg(&img, quality).ok_or("jpeg encode failed")?;
    if jpeg.len() >= orig_size {
        return Ok(false);
    }
    fs::write(output, jpeg)?;
    Ok(true)
}

// ------- PNG -------
fn compress_png(input: &Path, output: &Path, max_dim: u32) -> AnyResult<bool> {
    let orig_size = fs::metadata(input)?.len();
    let img = shrink(image::open(input)?, max_dim);

    let out = fs::File::create(output)?;
    let enc = PngEncoder::new_with_quality(out, CompressionType::Best, PngFilter::Adaptive);
    img.write_with_encoder(enc)?;

    Ok(fs::metadata(output)?.len() < orig_size)
}

// ---------- PDF ----------

fn compress_pdf(input: &Path, output: &Path, quality: u8, max_dim: u32) -> AnyResult<bool> {
    let orig_size = fs::metadata(input)?.len();
    let mut doc = lopdf::Document::load(input)?;

    compress_pdf_images(&mut doc, quality, max_dim);

    doc.compress();
    let mut out = fs::File::create(output)?;
    doc.save_modern(&mut out)?;
    drop(out);

    Ok(fs::metadata(output)?.len() < orig_size)
}

fn name_is(obj: Option<&Object>, want: &[u8]) -> bool {
    obj.and_then(|o| o.as_name().ok()) == Some(want)
}

fn is_image_stream(stream: &Stream) -> bool {
    stream
        .dict
        .get(b"Subtype")
        .and_then(|s| s.as_name())
        .is_ok_and(|s| s == b"Image")
}

fn compress_pdf_images(doc: &mut lopdf::Document, quality: u8, max_dim: u32) {
    let ids: Vec<_> = doc
        .objects
        .iter()
        .filter_map(|(id, o)| match o {
            Object::Stream(s) if is_image_stream(s) => Some(*id),
            _ => None,
        })
        .collect();

    eprintln!("Found {} image streams", ids.len());

    for id in ids {
        let Ok(Object::Stream(stream)) = doc.get_object_mut(id) else {
            continue;
        };

        let filter = filter_name(stream);
        let orig_len = stream.content.len();

        if orig_len < 20_000 {
            eprintln!("skip {:?}: too small ({} bytes)", id, orig_len);
            continue;
        }

        let img = match filter.as_deref() {
            Some(b"DCTDecode") => {
                let is_cmyk = name_is(stream.dict.get(b"ColorSpace").ok(), b"DeviceCMYK");
                let inverted = stream
                    .dict
                    .get(b"Decode")
                    .ok()
                    .and_then(|d| d.as_array().ok())
                    .and_then(|a| a.first())
                    .and_then(|v| v.as_float().ok())
                    == Some(1.0);
                if is_cmyk {
                    decode_cmyk_jpeg(&stream.content, inverted)
                } else {
                    image::load_from_memory(&stream.content).ok()
                }
            }
            Some(b"FlateDecode") => decode_flate_image(stream),
            _ => None,
        };

        let Some(img) = img else {
            eprintln!(
                "skip {:?}: unsupported or decode failed (filter={:?}, cs={:?})",
                id,
                stream.dict.get(b"Filter").ok(),
                stream.dict.get(b"ColorSpace").ok()
            );
            continue;
        };

        let (img, cs) = normalize(shrink(img, max_dim));
        let Some(jpeg) = encode_jpeg(&img, quality) else {
            continue;
        };

        eprintln!(
            "img {:?}: {} -> {} bytes ({}x{}) replace={}",
            id,
            orig_len,
            jpeg.len(),
            img.width(),
            img.height(),
            jpeg.len() < orig_len
        );

        if jpeg.len() < orig_len {
            stream.dict.set("Width", img.width() as i64);
            stream.dict.set("Height", img.height() as i64);
            stream.dict.set("ColorSpace", Object::Name(cs.to_vec()));
            stream.dict.set("BitsPerComponent", 8);
            stream
                .dict
                .set("Filter", Object::Name(b"DCTDecode".to_vec()));
            stream.dict.remove(b"Decode");
            stream.dict.remove(b"DecodeParms");
            stream.set_content(jpeg); // also updates /Length
        }
    }
}

fn filter_name(stream: &Stream) -> Option<Vec<u8>> {
    match stream.dict.get(b"Filter") {
        Ok(Object::Name(n)) => Some(n.clone()),
        Ok(Object::Array(a)) if a.len() == 1 => a[0].as_name().ok().map(|n| n.to_vec()),
        _ => None,
    }
}

fn dict_int(stream: &Stream, key: &[u8]) -> Option<i64> {
    stream.dict.get(key).ok().and_then(|o| o.as_i64().ok())
}

/// Decode a FlateDecode image (raw 8-bit RGB or Gray pixels) into an image.
/// Returns None for anything it can't handle safely.
fn decode_flate_image(stream: &Stream) -> Option<DynamicImage> {
    if dict_int(stream, b"BitsPerComponent") != Some(8) {
        return None;
    }

    // Skip PNG/TIFF predictors (common in PDFs made from PNGs).
    let parms = stream.dict.get(b"DecodeParms").ok().and_then(|p| match p {
        Object::Array(a) => a.first(),
        other => Some(other),
    });
    if let Some(p) = parms {
        let predictor = p
            .as_dict()
            .ok()?
            .get(b"Predictor")
            .ok()
            .and_then(|v| v.as_i64().ok())
            .unwrap_or(1);
        if predictor > 1 {
            return None;
        }
    }

    let comps: usize = match stream
        .dict
        .get(b"ColorSpace")
        .ok()
        .and_then(|o| o.as_name().ok())
    {
        Some(b"DeviceRGB") => 3,
        Some(b"DeviceGray") => 1,
        _ => return None, // Indexed, ICCBased, CMYK, etc.
    };

    let w = dict_int(stream, b"Width")? as u32;
    let h = dict_int(stream, b"Height")? as u32;
    let raw = stream.decompressed_content().ok()?;
    if raw.len() != w as usize * h as usize * comps {
        return None;
    }

    if comps == 3 {
        ImageBuffer::from_raw(w, h, raw).map(DynamicImage::ImageRgb8)
    } else {
        ImageBuffer::from_raw(w, h, raw).map(DynamicImage::ImageLuma8)
    }
}
