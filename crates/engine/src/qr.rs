//! QR codes (Insert › QR Code): a link, an e-mail address or any text as a picture, made on the
//! computer itself; the text goes nowhere. Ported from KhianKrub's `krub-qr` (Chanon Sarasuk,
//! MIT OR Apache-2.0).
//!
//! Error correction level M, a quiet zone of four modules all round, a white background. [`png`]
//! draws whole pixels per module so the picture stays sharp; [`svg`] is one path of module squares.
//! A code with a [`Logo`] is made at level H (about 30% can be covered) and the logo sits on a white
//! plate over the middle modules, at most [`LOGO_SIZES`]' largest share of the code's width.

use qrcode::{Color, EcLevel, QrCode};

/// The quiet zone round the code, in modules (the QR standard's four).
pub const QUIET: usize = 4;
/// Past this many characters the code gets dense and hard to scan: the dialogs warn.
pub const LONG_TEXT: usize = 1000;
/// The pixel width [`png`] aims for (about 1000 × 1000, sharp in print at 4 cm).
pub const PNG_TARGET: u32 = 1000;
/// The dialog's sizes: small, medium (the default), large, in centimetres.
pub const SIZES_CM: [f32; 3] = [3.0, 4.0, 6.0];
/// The dialog's colours: black (the default), navy, dark red, dark green.
pub const COLOURS: [[u8; 3]; 4] = [[0x00, 0x00, 0x00], [0x0E, 0x2F, 0x84], [0x7A, 0x1F, 0x1F], [0x1F, 0x5F, 0x3A]];

/// Why no code could be made.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QrError {
    /// Nothing to encode.
    Empty,
    /// More than a QR code holds.
    TooLong,
}

impl QrError {
    /// The English source text the apps translate.
    pub fn message(self) -> &'static str {
        match self {
            QrError::Empty => "Type or paste a link",
            QrError::TooLong => "This text is too long for a QR code",
        }
    }
}

impl std::fmt::Display for QrError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.message())
    }
}

impl std::error::Error for QrError {}

/// The code's modules without the quiet zone: `n` modules square, row by row, `true` = dark.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Matrix {
    pub n: usize,
    pub dark: Vec<bool>,
}

impl Matrix {
    /// Whether the module at column `x`, row `y` is dark (outside the code: light).
    pub fn at(&self, x: usize, y: usize) -> bool {
        x < self.n && y < self.n && self.dark.get(y * self.n + x).copied().unwrap_or(false)
    }

    /// Modules across including the quiet zone on both sides.
    pub fn width_with_quiet(&self) -> usize {
        self.n + 2 * QUIET
    }
}

/// The text the code holds: as typed, without the spaces and line breaks round it.
pub fn clean(text: &str) -> &str {
    text.trim()
}

/// Encode `text` (trimmed) at error correction level M.
pub fn matrix(text: &str) -> Result<Matrix, QrError> {
    matrix_for(text, false)
}

/// Encode `text` (trimmed) at level H when a logo will cover the middle, else at level M.
pub fn matrix_for(text: &str, logo: bool) -> Result<Matrix, QrError> {
    let text = clean(text);
    if text.is_empty() {
        return Err(QrError::Empty);
    }
    let level = if logo { EcLevel::H } else { EcLevel::M };
    let code = QrCode::with_error_correction_level(text.as_bytes(), level).map_err(|_| QrError::TooLong)?;
    let n = code.width();
    let dark = code.to_colors().into_iter().map(|c| c == Color::Dark).collect();
    Ok(Matrix { n, dark })
}

/// A warning to show under the field, or `None` when the text makes a good code. `Err` texts
/// can't be encoded at all (the dialogs disable Insert, Save and Copy); a long text still
/// encodes but warns.
pub fn check(text: &str) -> Result<Option<&'static str>, QrError> {
    check_for(text, false)
}

/// [`check`] for a code with or without a logo (level H holds less text).
pub fn check_for(text: &str, logo: bool) -> Result<Option<&'static str>, QrError> {
    matrix_for(text, logo)?;
    Ok((clean(text).chars().count() > LONG_TEXT).then_some("This QR code may be hard to scan"))
}

/// The code as RGBA pixels, `scale` pixels per module, quiet zone included, white background.
pub fn rgba(m: &Matrix, fg: [u8; 3], scale: u32) -> image::RgbaImage {
    let scale = scale.max(1);
    let side = m.width_with_quiet() as u32 * scale;
    image::RgbaImage::from_fn(side, side, |x, y| {
        let (mx, my) = ((x / scale) as usize, (y / scale) as usize);
        let dark = mx >= QUIET && my >= QUIET && m.at(mx - QUIET, my - QUIET);
        if dark { image::Rgba([fg[0], fg[1], fg[2], 255]) } else { image::Rgba([255, 255, 255, 255]) }
    })
}

/// [`rgba`] with a logo on a white plate in the middle.
pub fn rgba_with(m: &Matrix, fg: [u8; 3], scale: u32, logo: Option<(&Logo, usize)>) -> image::RgbaImage {
    let scale = scale.max(1);
    let mut img = rgba(m, fg, scale);
    let Some((logo, size)) = logo else { return img };
    let (p, s) = plate(m, size);
    let px = |modules: f32| modules * scale as f32;
    // The plate: the covered modules turned white.
    let (x0, side) = (((p + QUIET) as u32).saturating_mul(scale), (s as u32).saturating_mul(scale));
    for y in span(x0, side, img.height()) {
        for x in span(x0, side, img.width()) {
            img.put_pixel(x, y, image::Rgba([255, 255, 255, 255]));
        }
    }
    let (lx, ly, lw, lh) = logo_box(logo, (p + QUIET) as f32, s as f32);
    let (w, h) = ((px(lw).round() as u32).max(1), (px(lh).round() as u32).max(1));
    let small = image::imageops::resize(&logo.image, w, h, image::imageops::FilterType::Triangle);
    image::imageops::overlay(&mut img, &small, i64::from(px(lx).round() as u32), i64::from(px(ly).round() as u32));
    img
}

/// `start..start + len`, cut to `0..limit`.
fn span(start: u32, len: u32, limit: u32) -> std::ops::Range<u32> {
    start.min(limit)..start.saturating_add(len).min(limit)
}

/// Whole pixels per module for a picture about `px_target` pixels across (at least 1).
pub fn scale_for(m: &Matrix, px_target: u32) -> u32 {
    (px_target / m.width_with_quiet() as u32).max(1)
}

/// Encode an RGBA image as PNG bytes.
pub fn encode_png(img: &image::RgbaImage) -> Vec<u8> {
    let mut out = Vec::new();
    let enc = image::codecs::png::PngEncoder::new(&mut out);
    // Writing to a Vec can't fail for a well-formed image.
    let _ = image::ImageEncoder::write_image(enc, img.as_raw(), img.width(), img.height(), image::ExtendedColorType::Rgba8);
    out
}

/// The code as a square PNG about `px_target` pixels across (whole pixels per module), `fg` on
/// white.
pub fn png(text: &str, fg: [u8; 3], px_target: u32) -> Result<Vec<u8>, QrError> {
    png_with(text, fg, px_target, None)
}

/// [`png`] with a logo in the middle (`size` indexes [`LOGO_SIZES`]).
pub fn png_with(text: &str, fg: [u8; 3], px_target: u32, logo: Option<(&Logo, usize)>) -> Result<Vec<u8>, QrError> {
    let m = matrix_for(text, logo.is_some())?;
    Ok(encode_png(&rgba_with(&m, fg, scale_for(&m, px_target), logo)))
}

/// The code as an SVG picture: a white square and one path of module squares in `fg`, one user
/// unit per module, with `caption` (the link, say) in a line under it when given.
pub fn svg(text: &str, fg: [u8; 3], caption: Option<&str>) -> Result<String, QrError> {
    svg_with(text, fg, caption, None)
}

/// [`svg`] with a logo in the middle: the plate's modules left out and the logo embedded as a
/// PNG picture over them.
pub fn svg_with(text: &str, fg: [u8; 3], caption: Option<&str>, logo: Option<(&Logo, usize)>) -> Result<String, QrError> {
    let m = matrix_for(text, logo.is_some())?;
    let plate = logo.map(|(_, size)| plate(&m, size));
    let covered = |x: usize, y: usize| plate.is_some_and(|(p, s)| (p..p + s).contains(&x) && (p..p + s).contains(&y));
    let dark = |x: usize, y: usize| m.at(x, y) && !covered(x, y);
    let side = m.width_with_quiet();
    let mut path = String::new();
    for y in 0..m.n {
        let mut x = 0;
        while x < m.n {
            if dark(x, y) {
                // One rectangle per run of dark modules in the row keeps the file small.
                let start = x;
                while x < m.n && dark(x, y) {
                    x += 1;
                }
                path.push_str(&format!("M{} {}h{}v1h-{}z", start + QUIET, y + QUIET, x - start, x - start));
            } else {
                x += 1;
            }
        }
    }
    let colour = format!("#{:02X}{:02X}{:02X}", fg[0], fg[1], fg[2]);
    let caption = caption.map(clean).filter(|c| !c.is_empty());
    // The caption line: 2.4 modules high, under the code inside the quiet zone's white.
    let height = if caption.is_some() { side + 3 } else { side };
    let mut out = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {side} {height}\" width=\"{w}\" height=\"{h}\" shape-rendering=\"crispEdges\">\n\
         <rect width=\"{side}\" height=\"{height}\" fill=\"#FFFFFF\"/>\n\
         <path fill=\"{colour}\" d=\"{path}\"/>\n",
        w = side * 10,
        h = height * 10,
    );
    if let (Some((logo, _)), Some((p, s))) = (logo, plate) {
        let (x, y, w, h) = logo_box(logo, (p + QUIET) as f32, s as f32);
        out.push_str(&format!(
            "<image x=\"{x}\" y=\"{y}\" width=\"{w}\" height=\"{h}\" href=\"data:image/png;base64,{data}\"/>\n",
            data = base64_encode(&logo.png),
        ));
    }
    if let Some(c) = caption {
        out.push_str(&format!(
            "<text x=\"{x}\" y=\"{y}\" text-anchor=\"middle\" font-family=\"sans-serif\" font-size=\"2\" fill=\"{colour}\" textLength=\"{len}\" lengthAdjust=\"spacingAndGlyphs\">{t}</text>\n",
            x = side as f32 / 2.0,
            y = side as f32 - 0.5,
            len = caption_length(c, side),
            t = escape(c),
        ));
    }
    out.push_str("</svg>\n");
    Ok(out)
}

/// A caption no wider than the picture (squeezed only when it would run over).
fn caption_length(c: &str, side: usize) -> f32 {
    let natural = c.chars().count() as f32 * 1.1;
    natural.min(side as f32 - 2.0)
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// The file name to suggest, without the extension: `qr-<host>` for a web link (the part after
/// `://` up to the first `/`, `?` or `#`, and after a `user@`), `qr-<domain>` for an e-mail
/// address, else `qr-code`.
pub fn file_stem(text: &str) -> String {
    let t = clean(text);
    let lower = t.to_ascii_lowercase();
    let host = if let Some(i) = lower.find("://") {
        let rest = &t[i + 3..];
        let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
        let auth = &rest[..end];
        let auth = auth.rsplit('@').next().unwrap_or(auth);
        Some(auth.split(':').next().unwrap_or(auth).to_string())
    } else if let Some(addr) = lower.strip_prefix("mailto:").map(|_| &t[7..]).or(Some(t)).filter(|a| a.contains('@') && !a.contains(' ')) {
        let d = addr.rsplit('@').next().unwrap_or("");
        Some(d.split(['?', '/']).next().unwrap_or(d).to_string())
    } else {
        None
    };
    let host: String = host.unwrap_or_default().chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-')).collect();
    let host = host.trim_matches(['.', '-']);
    if host.is_empty() { "qr-code".to_string() } else { format!("qr-{host}") }
}

/// Whether `text` looks like something worth a QR code without asking: a web address or an
/// e-mail link. The dialogs prefill from the clipboard only when it does.
pub fn looks_like_link(text: &str) -> bool {
    let t = clean(text).to_ascii_lowercase();
    !t.contains(char::is_whitespace) && (t.starts_with("http://") || t.starts_with("https://") || t.starts_with("mailto:"))
}

/// The logo plate's sizes, as shares of the code's width (quiet zone not counted): small,
/// medium (the default), large. The plate is white and the logo sits inside it with a margin.
pub const LOGO_SIZES: [f32; 3] = [0.22, 0.27, 0.32];
/// The logo size the dialog starts with: medium.
pub const DEFAULT_LOGO_SIZE: usize = 1;
/// The largest logo file read, bytes.
pub const LOGO_MAX_BYTES: usize = 20 << 20;
/// The largest logo picture decoded, pixels on a side.
const LOGO_MAX_SIDE: u32 = 12_000;
/// The longest side of the logo kept (the code is about 1000 pixels; the plate a third of it).
const LOGO_KEEP: u32 = 512;

/// A logo picture for the middle of a code: decoded once, shrunk to at most 512 pixels, kept as
/// pixels (for PNG pictures and the preview) and as PNG bytes (for SVG files and commands).
#[derive(Clone, PartialEq, Eq)]
pub struct Logo {
    pub image: image::RgbaImage,
    pub png: Vec<u8>,
}

impl std::fmt::Debug for Logo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Logo({}×{})", self.image.width(), self.image.height())
    }
}

/// Why a picture can't be a logo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogoError {
    /// Not a picture this app reads (PNG or JPG), or damaged.
    Unreadable,
    /// More than [`LOGO_MAX_BYTES`] or too many pixels.
    TooLarge,
}

impl LogoError {
    /// The English source text the apps translate.
    pub fn message(self) -> &'static str {
        match self {
            LogoError::Unreadable => "This picture can't be used as a logo: choose a PNG or JPG picture",
            LogoError::TooLarge => "This picture is too large for a logo",
        }
    }
}

impl std::fmt::Display for LogoError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.message())
    }
}

impl std::error::Error for LogoError {}

impl Logo {
    /// Read a picture file's bytes (PNG or JPG, whatever the app's `image` reads).
    pub fn from_bytes(bytes: &[u8]) -> Result<Logo, LogoError> {
        if bytes.len() > LOGO_MAX_BYTES {
            return Err(LogoError::TooLarge);
        }
        let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format().map_err(|_| LogoError::Unreadable)?;
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(LOGO_MAX_SIDE);
        limits.max_image_height = Some(LOGO_MAX_SIDE);
        limits.max_alloc = Some(512 << 20);
        reader.limits(limits);
        let img = reader.decode().map_err(|e| match e {
            image::ImageError::Limits(_) => LogoError::TooLarge,
            _ => LogoError::Unreadable,
        })?;
        if img.width() == 0 || img.height() == 0 {
            return Err(LogoError::Unreadable);
        }
        let img =
            if img.width().max(img.height()) > LOGO_KEEP { img.resize(LOGO_KEEP, LOGO_KEEP, image::imageops::FilterType::Lanczos3) } else { img };
        let image = img.to_rgba8();
        let png = encode_png(&image);
        Ok(Logo { image, png })
    }

    /// The logo from base64 text (a command's `logo` param).
    pub fn from_base64(text: &str) -> Result<Logo, LogoError> {
        if text.len() > LOGO_MAX_BYTES / 3 * 4 + 4 {
            return Err(LogoError::TooLarge);
        }
        Logo::from_bytes(&base64_decode(text).ok_or(LogoError::Unreadable)?)
    }

    /// The logo as base64 PNG (for a command's `logo` param).
    pub fn to_base64(&self) -> String {
        base64_encode(&self.png)
    }
}

/// The plate over the middle of `m` for logo size `size`: its first module (both ways) and its
/// side in modules. The side has the code's parity, so the plate is exactly centred, and leaves
/// the finder patterns (7 modules and a separator in each corner) clear.
pub fn plate(m: &Matrix, size: usize) -> (usize, usize) {
    let share = LOGO_SIZES.get(size).copied().unwrap_or(LOGO_SIZES[DEFAULT_LOGO_SIZE]);
    let mut side = ((m.n as f32 * share).round() as usize).max(3);
    if side % 2 != m.n % 2 {
        side -= 1;
    }
    let side = side.min(m.n.saturating_sub(16)).max(1);
    ((m.n - side) / 2, side)
}

/// Where the logo goes inside a plate at `start` (modules, quiet zone counted) of `side` modules:
/// a margin of a module (at least 8% of the plate) all round, the logo's own shape kept, centred.
/// Returns x, y, width, height in modules.
fn logo_box(logo: &Logo, start: f32, side: f32) -> (f32, f32, f32, f32) {
    let margin = (side * 0.08).max(1.0).min(side / 4.0);
    let room = side - 2.0 * margin;
    let (w, h) = (logo.image.width().max(1) as f32, logo.image.height().max(1) as f32);
    let k = room / w.max(h);
    let (lw, lh) = (w * k, h * k);
    (start + (side - lw) / 2.0, start + (side - lh) / 2.0, lw, lh)
}

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Standard base64 with padding.
pub fn base64_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b = [chunk.first().copied().unwrap_or(0), chunk.get(1).copied().unwrap_or(0), chunk.get(2).copied().unwrap_or(0)];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        for (i, shift) in [18u32, 12, 6, 0].into_iter().enumerate() {
            if i <= chunk.len() {
                out.push(char::from(B64[((n >> shift) & 63) as usize]));
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// Standard base64 (padding and whitespace allowed, a `data:…;base64,` prefix skipped); `None`
/// when it isn't base64.
pub fn base64_decode(text: &str) -> Option<Vec<u8>> {
    let text = text.split_once(";base64,").map_or(text, |(_, d)| d);
    let mut out = Vec::with_capacity(text.len() / 4 * 3);
    let (mut acc, mut bits) = (0u32, 0u32);
    for c in text.bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            b'=' | b' ' | b'\n' | b'\r' | b'\t' => continue,
            _ => return None,
        };
        acc = (acc << 6) | u32::from(v);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    Some(out)
}

/// Centimetres to points.
pub fn cm_to_pt(cm: f32) -> f32 {
    cm * 72.0 / 2.54
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_known_link_is_a_version_3_code() {
        // 25 bytes at level M fit version 2 (25 × 25 modules); 29 bytes need version 3.
        let m = matrix("https://doc4me.example.test").unwrap();
        assert_eq!(m.n, 29);
        assert_eq!(m.dark.len(), 29 * 29);
        // The three finder patterns: dark corners, light separator inside.
        assert!(m.at(0, 0) && m.at(28, 0) && m.at(0, 28));
        assert!(!m.at(1, 1) && m.at(2, 2));
        assert_eq!(m.width_with_quiet(), 37);
    }

    #[test]
    fn empty_and_too_long_texts_are_refused() {
        assert_eq!(matrix("   "), Err(QrError::Empty));
        assert_eq!(matrix(&"x".repeat(5000)), Err(QrError::TooLong));
        assert_eq!(check("https://example.com"), Ok(None));
        assert!(check(&"a".repeat(1200)).unwrap().is_some());
    }

    #[test]
    fn the_png_is_square_sharp_and_about_1000_pixels() {
        let bytes = png("https://doc4me.example.test", [0x0E, 0x2F, 0x84], PNG_TARGET).unwrap();
        assert_eq!(&bytes[..4], b"\x89PNG");
        let img = image::load_from_memory(&bytes).unwrap().to_rgba8();
        assert_eq!(img.width(), img.height());
        // 37 modules × 27 px.
        assert_eq!(img.width(), 999);
        // Quiet zone white, finder corner in the colour.
        assert_eq!(img.get_pixel(5, 5).0, [255, 255, 255, 255]);
        assert_eq!(img.get_pixel(4 * 27 + 1, 4 * 27 + 1).0, [0x0E, 0x2F, 0x84, 255]);
    }

    #[test]
    fn the_svg_is_one_path_with_an_optional_caption() {
        let s = svg("https://example.com/?a=1&b=2", [0, 0, 0], None).unwrap();
        assert!(s.contains("<path fill=\"#000000\" d=\"M4 4h7v1h-7z"));
        assert_eq!(s.matches("<path").count(), 1);
        assert!(s.contains("shape-rendering=\"crispEdges\""));
        assert!(!s.contains("<text"));
        let s = svg("https://example.com/?a=1&b=2", [0, 0, 0], Some("https://example.com/?a=1&b=2")).unwrap();
        assert!(s.contains(">https://example.com/?a=1&amp;b=2</text>"));
    }

    #[test]
    fn file_names_come_from_the_host() {
        assert_eq!(file_stem("https://doc4me.example.test"), "qr-doc4me.example.test");
        assert_eq!(file_stem("http://user@www.example.com:8080/path?q#x"), "qr-www.example.com");
        assert_eq!(file_stem("mailto:someone@example.org?subject=hi"), "qr-example.org");
        assert_eq!(file_stem("ข้อความอะไรก็ได้"), "qr-code");
        assert_eq!(file_stem(""), "qr-code");
    }

    fn logo_png(w: u32, h: u32) -> Vec<u8> {
        encode_png(&image::RgbaImage::from_pixel(w, h, image::Rgba([0xE0, 0x10, 0x10, 255])))
    }

    #[test]
    fn a_logo_makes_a_level_h_code_with_a_centred_plate() {
        let logo = Logo::from_bytes(&logo_png(40, 20)).unwrap();
        let m = matrix_for("https://doc4me.example.test", true).unwrap();
        // Level H needs a bigger code than M for the same text.
        assert!(m.n > matrix("https://doc4me.example.test").unwrap().n);
        for (size, share) in LOGO_SIZES.iter().enumerate() {
            let (p, s) = plate(&m, size);
            assert_eq!(p * 2 + s, m.n);
            // Clear of the finder patterns and at most the size's share.
            assert!(p >= 8 && (s as f32) <= m.n as f32 * share + 0.5);
        }
        assert!(plate(&m, 0).1 < plate(&m, 2).1);
        // Hostile sizes fall back to medium.
        assert_eq!(plate(&m, 99), plate(&m, DEFAULT_LOGO_SIZE));
        let img = rgba_with(&m, [0, 0, 0], 10, Some((&logo, 2)));
        let c = img.width() / 2;
        assert_eq!(img.get_pixel(c, c).0, [0xE0, 0x10, 0x10, 255]);
        // The plate's edge is white, the finder corner dark.
        let (p, _) = plate(&m, 2);
        let edge = ((p + QUIET) as u32) * 10 + 2;
        assert_eq!(img.get_pixel(edge, edge).0, [255, 255, 255, 255]);
        assert_eq!(img.get_pixel(4 * 10 + 1, 4 * 10 + 1).0, [0, 0, 0, 255]);
    }

    #[test]
    fn the_svg_embeds_the_logo_and_leaves_its_modules_out() {
        let logo = Logo::from_bytes(&logo_png(8, 8)).unwrap();
        let with = svg_with("https://example.com", [0, 0, 0], None, Some((&logo, 1))).unwrap();
        assert!(with.contains("<image ") && with.contains("href=\"data:image/png;base64,iVBOR"));
        let plain = svg_with("https://example.com", [0, 0, 0], None, None).unwrap();
        assert!(!plain.contains("<image") && plain == svg("https://example.com", [0, 0, 0], None).unwrap());
        assert!(png_with("https://example.com", [0, 0, 0], PNG_TARGET, Some((&logo, 0))).unwrap().starts_with(b"\x89PNG"));
    }

    #[test]
    fn logos_are_read_shrunk_and_refused_safely() {
        let big = Logo::from_bytes(&logo_png(1200, 600)).unwrap();
        assert_eq!((big.image.width(), big.image.height()), (512, 256));
        assert_eq!(Logo::from_bytes(b"not a picture"), Err(LogoError::Unreadable));
        assert_eq!(Logo::from_bytes(&[]), Err(LogoError::Unreadable));
        assert_eq!(Logo::from_bytes(&vec![0u8; LOGO_MAX_BYTES + 1]), Err(LogoError::TooLarge));
        assert_eq!(Logo::from_base64("%%%"), Err(LogoError::Unreadable));
        let back = Logo::from_base64(&big.to_base64()).unwrap();
        assert_eq!(back.image, big.image);
        for bytes in [&b""[..], b"f", b"fo", b"foo", b"foob", b"\xff\x00\x10"] {
            assert_eq!(base64_decode(&base64_encode(bytes)).as_deref(), Some(bytes));
        }
        assert_eq!(base64_encode(b"foob"), "Zm9vYg==");
        assert_eq!(base64_decode("data:image/png;base64,Zm9v").as_deref(), Some(&b"foo"[..]));
    }

    #[test]
    fn level_h_holds_less_text() {
        let long = "x".repeat(1500);
        assert!(check_for(&long, false).is_ok());
        assert_eq!(check_for(&long, true), Err(QrError::TooLong));
    }

    #[test]
    fn only_links_count_as_links() {
        assert!(looks_like_link(" https://example.com "));
        assert!(!looks_like_link("hello world"));
        assert!(!looks_like_link("https://a b"));
    }
}
