//! Rendering av SVG till PNG med `resvg` (sida-vid-sida-bilderna i rapporten) och
//! omkodning av originalraster som en webbläsare inte visar (TIFF, BMP) till PNG.
//!
//! Text i SVG:n renderas med systemets typsnitt. Avbilden `FROM scratch` har inga
//! typsnitt, så där syns `<text>`-element inte i PNG:n (rapporten säger det); banor,
//! ytor och linjer renderas alltid.

use std::sync::Arc;

use resvg::tiny_skia;
use resvg::usvg;

/// Största sida (pixlar) när ingen originalstorlek finns.
pub const MAX_SIDE: u32 = 1600;

/// Typsnitt för text i SVG.
pub struct Fonts {
    db: Arc<usvg::fontdb::Database>,
}

impl Fonts {
    /// Systemets typsnitt (kan vara inga alls).
    pub fn system() -> Self {
        let mut db = usvg::fontdb::Database::new();
        db.load_system_fonts();
        Self { db: Arc::new(db) }
    }

    /// Inga typsnitt (tester).
    pub fn none() -> Self {
        Self {
            db: Arc::new(usvg::fontdb::Database::new()),
        }
    }

    /// Antal typsnitt (ansikten).
    pub fn len(&self) -> usize {
        self.db.len()
    }

    /// Sant utan typsnitt.
    pub fn is_empty(&self) -> bool {
        self.db.is_empty()
    }
}

/// Renderar en SVG till PNG på vit bakgrund. Med `fit` skalas bilden (med bibehållna
/// proportioner) till att rymmas i originalets bredd × höjd; annars används SVG:ns egen
/// storlek, begränsad till [`MAX_SIDE`].
pub fn svg_to_png(svg: &[u8], fit: Option<(u32, u32)>, fonts: &Fonts) -> Result<Vec<u8>, String> {
    let db = fonts.db.clone();
    let resolver = usvg::FontdbResolver::new(move || db);
    let resolvers = usvg::Resolvers {
        font: &resolver,
        ..usvg::Resolvers::default()
    };
    let tree = usvg::Tree::from_data(svg, &usvg::Options::default(), &resolvers)
        .map_err(|e| format!("cannot parse SVG: {e}"))?;
    let size = tree.size();
    let (sw, sh) = (size.width(), size.height());
    let scale = match fit {
        Some((w, h)) if w > 0 && h > 0 => (w as f32 / sw).min(h as f32 / sh),
        _ => (MAX_SIDE as f32 / sw.max(sh)).min(1.0),
    };
    let w = ((sw * scale).round() as u32).max(1);
    let h = ((sh * scale).round() as u32).max(1);
    let mut pixmap = tiny_skia::Pixmap::new(w, h).ok_or_else(|| format!("invalid size {w}×{h}"))?;
    pixmap.fill(tiny_skia::Color::WHITE);
    resvg::render(
        &tree,
        tiny_skia::Transform::from_scale(scale, scale),
        &mut pixmap.as_mut(),
    );
    pixmap
        .encode_png()
        .map_err(|e| format!("cannot encode PNG: {e}"))
}

/// Originalbilden i ett format som visas i en webbläsare: PNG, JPEG, GIF och WebP
/// oförändrade, övriga (TIFF, BMP) omkodade till PNG. Returnerar (byte, ändelse).
pub fn displayable(bytes: &[u8]) -> Result<(Vec<u8>, &'static str), String> {
    use crate::images::ImageFormat;
    match ImageFormat::detect(bytes) {
        Some(f @ (ImageFormat::Png | ImageFormat::Jpeg | ImageFormat::Gif | ImageFormat::Webp)) => {
            Ok((bytes.to_vec(), f.extension()))
        }
        Some(_) => {
            let img = image::load_from_memory(bytes).map_err(|e| e.to_string())?;
            let mut out = std::io::Cursor::new(Vec::new());
            img.write_to(&mut out, image::ImageFormat::Png)
                .map_err(|e| e.to_string())?;
            Ok((out.into_inner(), "png"))
        }
        None => Err("unknown image format".to_owned()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 200 100" width="200" height="100"><rect x="0" y="0" width="100" height="100" fill="#ff0000"/><text x="110" y="50">Åsa</text></svg>"##;

    fn decode(png: &[u8]) -> image::RgbaImage {
        image::load_from_memory(png).unwrap().to_rgba8()
    }

    #[test]
    fn fr21_resvg_renders_svg_at_original_size() {
        let png = svg_to_png(SVG.as_bytes(), Some((400, 400)), &Fonts::none()).unwrap();
        let img = decode(&png);
        // 200×100 skalat till att rymmas i 400×400: 400×200.
        assert_eq!(img.dimensions(), (400, 200));
        assert_eq!(img.get_pixel(50, 100).0, [255, 0, 0, 255]);
        assert_eq!(img.get_pixel(350, 10).0, [255, 255, 255, 255]);
    }

    #[test]
    fn fr21_resvg_uses_svg_size_without_original() {
        let png = svg_to_png(SVG.as_bytes(), None, &Fonts::none()).unwrap();
        assert_eq!(decode(&png).dimensions(), (200, 100));
        assert!(svg_to_png(b"<svg><g></svg>", None, &Fonts::none()).is_err());
    }

    #[test]
    fn displayable_converts_tiff_to_png() {
        let mut tiff = std::io::Cursor::new(Vec::new());
        image::RgbImage::new(4, 3)
            .write_to(&mut tiff, image::ImageFormat::Tiff)
            .unwrap();
        let (bytes, ext) = displayable(tiff.get_ref()).unwrap();
        assert_eq!(ext, "png");
        assert_eq!(decode(&bytes).dimensions(), (4, 3));
        let png = bytes.clone();
        assert_eq!(displayable(&png).unwrap(), (png, "png"));
        assert!(displayable(b"nope").is_err());
    }
}
