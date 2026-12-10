//! Förbehandling av en bild före `svg-worker`, likadan som Unlimited-SVG:s egen klient
//! (`infer_vllm.py`, se `docs/steg0-modeller.md` 1.5):
//!
//! 1. Avkodning och EXIF-orientering (`ImageOps.exif_transpose`): orienteringen läses
//!    ur bildens metadata (JPEG-EXIF, men `image` läser den även för PNG/WebP/TIFF)
//!    och tillämpas.
//! 2. Alfa läggs mot vit bakgrund (`flatten_alpha`); bilder utan alfa blir RGB.
//! 3. `ImageOps.pad(…, (2048, 2048), BICUBIC, color=(127,127,127))`: skalas så att
//!    längsta sidan blir 2048 med bibehållna proportioner (även uppskalning, som i
//!    PIL), centreras och fylls ut med grått 127. Geometrin räknas exakt som i PIL
//!    (Pythons `round`, alltså avrundning till jämnt). Skalningen görs med Catmull-Rom
//!    (`image::imageops::FilterType::CatmullRom`), samma kubiska kärna (a = −0,5) som
//!    PIL:s BICUBIC; enskilda pixelvärden kan skilja någon enhet.
//! 4. PNG, base64, `data:image/png;base64,…`.
//!
//! [`PREPROCESS_VERSION`] ingår i `svg_params`: ändras förbehandlingen ska den höjas,
//! så att befintliga SVG:er genereras om.

use std::io::Cursor;

use image::imageops::FilterType;
use image::{DynamicImage, ImageDecoder, ImageReader, Rgb, RgbImage};

/// Version av förbehandlingen (ingår i `svg_params`).
pub const PREPROCESS_VERSION: &str = "pad2048-catmullrom-v1";
/// Dukens sida i pixlar (Unlimited-SVG:s `BASE_SIZE`/`IMAGE_SIZE` efter patchen).
pub const CANVAS: u32 = 2048;
/// Utfyllnadens gråton.
pub const PAD_GRAY: u8 = 127;

/// Avkodar en bild (första bildrutan för GIF) och tillämpar EXIF-orienteringen.
pub fn decode_oriented(bytes: &[u8]) -> Result<DynamicImage, String> {
    let reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|e| e.to_string())?;
    let mut decoder = reader.into_decoder().map_err(|e| e.to_string())?;
    let orientation = decoder.orientation().ok();
    let mut img = DynamicImage::from_decoder(decoder).map_err(|e| e.to_string())?;
    if let Some(o) = orientation {
        img.apply_orientation(o);
    }
    Ok(img)
}

/// Alfa mot vit bakgrund; bilder utan alfa konverteras bara till RGB.
pub fn flatten_alpha(img: &DynamicImage) -> RgbImage {
    if !img.color().has_alpha() {
        return img.to_rgb8();
    }
    let rgba = img.to_rgba8();
    RgbImage::from_fn(rgba.width(), rgba.height(), |x, y| {
        let p = rgba.get_pixel(x, y).0;
        let a = u32::from(p[3]);
        let blend = |c: u8| ((u32::from(c) * a + 255 * (255 - a) + 127) / 255) as u8;
        Rgb([blend(p[0]), blend(p[1]), blend(p[2])])
    })
}

/// Pythons `round` (avrundning till jämnt vid exakt halva).
fn round_half_even(v: f64) -> f64 {
    let r = v.round();
    if (v - v.trunc()).abs() == 0.5 && r % 2.0 != 0.0 {
        r - v.signum()
    } else {
        r
    }
}

/// Geometrin i PIL:s `ImageOps.pad` för en kvadratisk duk: `(ny bredd, ny höjd, x, y)`.
pub fn pad_geometry(w: u32, h: u32, size: u32) -> (u32, u32, u32, u32) {
    let (wf, hf, s) = (f64::from(w.max(1)), f64::from(h.max(1)), f64::from(size));
    if w == h {
        (size, size, 0, 0)
    } else if w > h {
        let nh = (round_half_even(hf / wf * s) as u32).clamp(1, size);
        let y = round_half_even(f64::from(size - nh) * 0.5) as u32;
        (size, nh, 0, y)
    } else {
        let nw = (round_half_even(wf / hf * s) as u32).clamp(1, size);
        let x = round_half_even(f64::from(size - nw) * 0.5) as u32;
        (nw, size, x, 0)
    }
}

/// Skalar och centrerar på en `size`×`size`-duk med gråtonen [`PAD_GRAY`].
pub fn pad(rgb: &RgbImage, size: u32) -> RgbImage {
    let (nw, nh, x, y) = pad_geometry(rgb.width(), rgb.height(), size);
    let scaled = if (nw, nh) == rgb.dimensions() {
        rgb.clone()
    } else {
        image::imageops::resize(rgb, nw, nh, FilterType::CatmullRom)
    };
    let mut canvas = RgbImage::from_pixel(size, size, Rgb([PAD_GRAY; 3]));
    image::imageops::replace(&mut canvas, &scaled, i64::from(x), i64::from(y));
    canvas
}

/// PNG-kodning.
pub fn to_png(rgb: &RgbImage) -> Result<Vec<u8>, String> {
    let mut out = Cursor::new(Vec::new());
    rgb.write_to(&mut out, image::ImageFormat::Png)
        .map_err(|e| e.to_string())?;
    Ok(out.into_inner())
}

/// Standard-base64 med utfyllnad (RFC 4648).
pub fn base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b = [
            chunk[0],
            chunk.get(1).copied().unwrap_or(0),
            chunk.get(2).copied().unwrap_or(0),
        ];
        let n = u32::from(b[0]) << 16 | u32::from(b[1]) << 8 | u32::from(b[2]);
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(char::from(ALPHABET[(n >> (18 - 6 * i) & 63) as usize]));
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// En förbehandlad bild.
#[derive(Debug, Clone)]
pub struct Prepared {
    /// `data:image/png;base64,…` med den 2048×2048 stora duken.
    pub data_url: String,
    /// Originalets bredd efter orientering.
    pub width: u32,
    /// Originalets höjd efter orientering.
    pub height: u32,
}

/// Hela förbehandlingen från råa bildbyte till data-URL.
pub fn prepare(bytes: &[u8]) -> Result<Prepared, String> {
    let img = decode_oriented(bytes)?;
    prepare_decoded(&img)
}

/// Förbehandlingen för en redan avkodad (och orienterad) bild.
pub fn prepare_decoded(img: &DynamicImage) -> Result<Prepared, String> {
    let rgb = flatten_alpha(img);
    let (width, height) = rgb.dimensions();
    let canvas = pad(&rgb, CANVAS);
    let png = to_png(&canvas)?;
    Ok(Prepared {
        data_url: format!("data:image/png;base64,{}", base64(&png)),
        width,
        height,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    #[test]
    fn fr09_pad_geometry_matches_pil() {
        // Liggande: höjden skalas, centreras vertikalt.
        assert_eq!(pad_geometry(1200, 760, 2048), (2048, 1297, 0, 376));
        // Stående och uppskalning av små bilder.
        assert_eq!(pad_geometry(100, 400, 2048), (512, 2048, 768, 0));
        assert_eq!(pad_geometry(64, 64, 2048), (2048, 2048, 0, 0));
        // Udda utfyllnad: round(1.5) = 2, round(0.5) = 0 i Python.
        assert_eq!(pad_geometry(2048, 2045, 2048), (2048, 2045, 0, 2));
        assert_eq!(pad_geometry(2048, 2047, 2048), (2048, 2047, 0, 0));
        assert_eq!(round_half_even(2.5), 2.0);
        assert_eq!(round_half_even(3.5), 4.0);
        assert_eq!(round_half_even(1296.875), 1297.0);
    }

    #[test]
    fn fr09_pad_places_image_on_grey_canvas() {
        let rgb = RgbImage::from_pixel(400, 100, Rgb([0, 0, 0]));
        let out = pad(&rgb, 64);
        assert_eq!(out.dimensions(), (64, 64));
        // 400×100 → 64×16, y = 24.
        assert_eq!(out.get_pixel(0, 0).0, [PAD_GRAY; 3]);
        assert_eq!(out.get_pixel(32, 23).0, [PAD_GRAY; 3]);
        assert_eq!(out.get_pixel(32, 24).0, [0, 0, 0]);
        assert_eq!(out.get_pixel(32, 39).0, [0, 0, 0]);
        assert_eq!(out.get_pixel(32, 40).0, [PAD_GRAY; 3]);
    }

    #[test]
    fn fr09_flatten_alpha_on_white() {
        let mut rgba = image::RgbaImage::from_pixel(2, 1, Rgba([0, 0, 0, 0]));
        rgba.put_pixel(1, 0, Rgba([0, 0, 0, 255]));
        let flat = flatten_alpha(&DynamicImage::ImageRgba8(rgba));
        assert_eq!(flat.get_pixel(0, 0).0, [255, 255, 255]);
        assert_eq!(flat.get_pixel(1, 0).0, [0, 0, 0]);
    }

    #[test]
    fn fr09_prepare_produces_2048_png_data_url() {
        let bytes = std::fs::read(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../tests/fixtures/corpus/bilder/organisationsschema.png"),
        )
        .unwrap();
        let p = prepare(&bytes).unwrap();
        assert_eq!((p.width, p.height), (1200, 760));
        let b64 = p.data_url.strip_prefix("data:image/png;base64,").unwrap();
        let png = crate::clients::docling::mapper::decode_data_uri(&p.data_url)
            .unwrap()
            .1;
        assert!(b64.len() > 100);
        let img = image::load_from_memory(&png).unwrap();
        assert_eq!((img.width(), img.height()), (2048, 2048));
        let rgb = img.to_rgb8();
        assert_eq!(rgb.get_pixel(0, 0).0, [PAD_GRAY; 3]);
        assert_eq!(rgb.get_pixel(1024, 375).0, [PAD_GRAY; 3]);
        assert_ne!(rgb.get_pixel(1024, 376).0, [PAD_GRAY; 3]);
    }

    #[test]
    fn fr09_base64_rfc4648() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
    }

    #[test]
    fn fr09_exif_orientation_applied() {
        // Minimal JPEG med EXIF-orientering 6 (90° medurs): 16×8 blir 8×16.
        let rgb = RgbImage::from_pixel(16, 8, Rgb([200, 10, 10]));
        let mut jpg = Vec::new();
        image::codecs::jpeg::JpegEncoder::new(&mut jpg)
            .encode_image(&rgb)
            .unwrap();
        // APP1/Exif med en IFD-post: Orientation (0x0112) = 6, big endian.
        let tiff: Vec<u8> = [
            &b"MM\0*"[..],
            &[0, 0, 0, 8],
            &[0, 1],
            &[0x01, 0x12, 0, 3, 0, 0, 0, 1, 0, 6, 0, 0],
            &[0, 0, 0, 0],
        ]
        .concat();
        let mut app1 = b"Exif\0\0".to_vec();
        app1.extend_from_slice(&tiff);
        let len = u16::try_from(app1.len() + 2).unwrap().to_be_bytes();
        let mut with_exif = vec![0xFF, 0xD8, 0xFF, 0xE1, len[0], len[1]];
        with_exif.extend_from_slice(&app1);
        with_exif.extend_from_slice(&jpg[2..]);
        let img = decode_oriented(&with_exif).unwrap();
        assert_eq!((img.width(), img.height()), (8, 16));
        let p = prepare(&with_exif).unwrap();
        assert_eq!((p.width, p.height), (8, 16));
    }
}
