//! Uppdelning av flersidig TIFF i en PNG per sida.
//!
//! docling-rs konverterar bara första sidan i en flersidig TIFF (även med `pages=1-2`),
//! så `docmirror` delar upp filen själv och skickar varje sida som PNG. PNG väljs
//! eftersom den är förlustfri och kan bära samma pixeldata (1-bit svartvitt, gråskala,
//! RGB/RGBA, 8 eller 16 bitar) utan omräkning. Avkodningen görs med de rena
//! Rust-craterna `tiff` (CCITT G3/G4, LZW, Deflate, PackBits, okomprimerat; ingen JPEG
//! i TIFF) och `png`.
//!
//! `tiff` vänder `WhiteIsZero` till `BlackIsZero`, och packade 1/2/4-bitarsrader har
//! samma layout i TIFF och PNG (MSB först, varje rad börjar på en hel byte), så
//! raderna kan skrivas direkt.

use std::io::Cursor;

use tiff::ColorType;
use tiff::decoder::{Decoder, DecodingResult, Limits};

/// Sidorna i en TIFF som PNG-filer, i ordning. Fel om filen inte kan avkodas eller
/// har ett pixelformat som inte stöds (t.ex. palett, CMYK).
pub fn split_tiff(bytes: &[u8]) -> Result<Vec<Vec<u8>>, String> {
    let mut dec = Decoder::new(Cursor::new(bytes))
        .map_err(|e| format!("cannot read TIFF: {e}"))?
        .with_limits(Limits::default());
    let mut pages = Vec::new();
    loop {
        let (w, h) = dec
            .dimensions()
            .map_err(|e| format!("page {}: {e}", pages.len() + 1))?;
        let ct = dec
            .colortype()
            .map_err(|e| format!("page {}: {e}", pages.len() + 1))?;
        let img = dec
            .read_image()
            .map_err(|e| format!("page {}: {e}", pages.len() + 1))?;
        pages
            .push(encode_png(w, h, ct, img).map_err(|e| format!("page {}: {e}", pages.len() + 1))?);
        if !dec.more_images() {
            break;
        }
        dec.next_image()
            .map_err(|e| format!("page {}: {e}", pages.len() + 1))?;
    }
    Ok(pages)
}

/// Antal sidor (bilder i huvudkedjan) i en TIFF.
pub fn tiff_page_count(bytes: &[u8]) -> Result<usize, String> {
    let mut dec = Decoder::new(Cursor::new(bytes)).map_err(|e| format!("cannot read TIFF: {e}"))?;
    let mut n = 1;
    while dec.more_images() {
        dec.next_image().map_err(|e| e.to_string())?;
        n += 1;
    }
    Ok(n)
}

fn encode_png(w: u32, h: u32, ct: ColorType, img: DecodingResult) -> Result<Vec<u8>, String> {
    use png::{BitDepth, ColorType as P};
    let (color, depth, data): (P, BitDepth, Vec<u8>) = match (ct, img) {
        (ColorType::Gray(bits @ (1 | 2 | 4 | 8)), DecodingResult::U8(d)) => {
            let depth = match bits {
                1 => BitDepth::One,
                2 => BitDepth::Two,
                4 => BitDepth::Four,
                _ => BitDepth::Eight,
            };
            (P::Grayscale, depth, d)
        }
        (ColorType::Gray(16), DecodingResult::U16(d)) => (P::Grayscale, BitDepth::Sixteen, be(&d)),
        (ColorType::GrayA(8), DecodingResult::U8(d)) => (P::GrayscaleAlpha, BitDepth::Eight, d),
        (ColorType::GrayA(16), DecodingResult::U16(d)) => {
            (P::GrayscaleAlpha, BitDepth::Sixteen, be(&d))
        }
        (ColorType::RGB(8), DecodingResult::U8(d)) => (P::Rgb, BitDepth::Eight, d),
        (ColorType::RGB(16), DecodingResult::U16(d)) => (P::Rgb, BitDepth::Sixteen, be(&d)),
        (ColorType::RGBA(8), DecodingResult::U8(d)) => (P::Rgba, BitDepth::Eight, d),
        (ColorType::RGBA(16), DecodingResult::U16(d)) => (P::Rgba, BitDepth::Sixteen, be(&d)),
        (other, _) => return Err(format!("unsupported TIFF pixel format {other:?}")),
    };
    let channels: u64 = match color {
        P::Grayscale => 1,
        P::GrayscaleAlpha => 2,
        P::Rgb => 3,
        _ => 4,
    };
    let row_bytes = (u64::from(w) * channels * depth as u64).div_ceil(8);
    if data.len() as u64 != row_bytes * u64::from(h) {
        return Err(format!(
            "unexpected pixel buffer size {} for {w}×{h} ({color:?}, {depth:?})",
            data.len()
        ));
    }
    let mut out = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut out, w, h);
        enc.set_color(color);
        enc.set_depth(depth);
        let mut writer = enc.write_header().map_err(|e| e.to_string())?;
        writer.write_image_data(&data).map_err(|e| e.to_string())?;
        writer.finish().map_err(|e| e.to_string())?;
    }
    Ok(out)
}

fn be(d: &[u16]) -> Vec<u8> {
    d.iter().flat_map(|v| v.to_be_bytes()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::images::ImageFormat;

    fn corpus(rel: &str) -> Vec<u8> {
        let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/fixtures/corpus")
            .join(rel);
        std::fs::read(p).unwrap()
    }

    #[test]
    fn fr05_multipage_tiff_is_split_into_png_pages() {
        let tiff = corpus("bilder/skannad-sida.tiff");
        assert_eq!(tiff_page_count(&tiff).unwrap(), 2);
        let pages = split_tiff(&tiff).unwrap();
        assert_eq!(pages.len(), 2);
        let src_dims = ImageFormat::Tiff.dimensions(&tiff).unwrap();
        for p in &pages {
            assert_eq!(ImageFormat::detect(p), Some(ImageFormat::Png));
            assert_eq!(ImageFormat::Png.dimensions(p), Some(src_dims));
            // Avkodbar och mestadels vit (svart text på vitt papper).
            let mut dec = png::Decoder::new(Cursor::new(p.as_slice()))
                .read_info()
                .unwrap();
            let mut buf = vec![0; dec.output_buffer_size().unwrap()];
            let info = dec.next_frame(&mut buf).unwrap();
            assert_eq!(info.bit_depth, png::BitDepth::One);
            let ones: u32 = buf[..info.buffer_size()]
                .iter()
                .map(|b| b.count_ones())
                .sum();
            let total = u64::from(info.width) * u64::from(info.height);
            assert!(
                u64::from(ones) * 10 > total * 8,
                "expected mostly white page: {ones} of {total}"
            );
        }
        assert_ne!(pages[0], pages[1]);
    }

    #[test]
    fn single_image_formats_are_not_tiff() {
        assert!(split_tiff(b"\x89PNG\r\n\x1a\n").is_err());
    }
}
