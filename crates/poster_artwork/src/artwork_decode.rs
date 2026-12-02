//! Decoding a downloaded image into the pixels a poster tile shows.

use std::io::Cursor;

use image::{ImageReader, Limits};

use crate::ArtworkError;

/// Posters are shown at most this many pixels wide (details poster); wider images are shrunk so
/// each one costs well under a megabyte of memory instead of up to 25 MB.
pub const MAX_ARTWORK_WIDTH: u32 = 360;
/// Tallest details portrait poster kept in memory.
pub const MAX_ARTWORK_HEIGHT: u32 = 540;
/// Poster tiles are decoded this wide: a tile is shown about 160 px wide, and a fixed cap keeps
/// every PC bounded (see `docs/MEMORY.md`).
pub const TILE_ARTWORK_WIDTH: u32 = 240;
/// Tallest poster tile kept in memory (2:3 portrait).
pub const TILE_ARTWORK_HEIGHT: u32 = 360;
/// Wide hero and details backdrops are decoded up to 1280 px wide so full-width cinema banners
/// stay sharp without multi-MB originals.
pub const HERO_ARTWORK_WIDTH: u32 = 1280;
/// Tallest hero or details backdrop kept in memory (16:9 HD; stops portrait fallbacks from
/// decoding to 1280x1920).
pub const HERO_ARTWORK_HEIGHT: u32 = 720;
/// Title logos are decoded up to 500 px wide so transparent wordmarks stay crisp on HiDPI screens.
pub const LOGO_ARTWORK_WIDTH: u32 = 500;
/// Tallest title logo kept in memory.
pub const LOGO_ARTWORK_HEIGHT: u32 = 250;
/// Episode thumbnails are drawn in a 128x72 box; 224x144 keeps them sharp on HiDPI at ~1/4 the
/// memory of a full poster.
pub const EPISODE_THUMB_WIDTH: u32 = 224;
/// Tallest episode thumbnail kept in memory.
pub const EPISODE_THUMB_HEIGHT: u32 = 144;
/// Cast portraits are drawn in a 76x76 circle; 128x128 keeps them sharp at ~1/10 the memory of a
/// full poster.
pub const AVATAR_ARTWORK_WIDTH: u32 = 128;
/// Tallest cast portrait kept in memory.
pub const AVATAR_ARTWORK_HEIGHT: u32 = 128;
/// Repository, plugin, and live-channel list icons are drawn in a 36-64 px box; 96x96 keeps them
/// sharp at 2x scaling while costing a fraction of a tile.
pub const ICON_ARTWORK_WIDTH: u32 = 96;
/// Tallest icon kept in memory.
pub const ICON_ARTWORK_HEIGHT: u32 = 96;
/// Upper bound on memory `image` may allocate while decoding a single compressed file, guarding
/// against huge malformed image bombs.
pub const MAX_DECODE_ALLOC_BYTES: u64 = 64 * 1024 * 1024;

/// How wide and tall a decoded image may be.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ArtworkSize {
    /// A poster tile in a row or grid: [`TILE_ARTWORK_WIDTH`] x [`TILE_ARTWORK_HEIGHT`].
    Tile,
    /// Details portrait poster: [`MAX_ARTWORK_WIDTH`] x [`MAX_ARTWORK_HEIGHT`].
    Full,
    /// Full-width Home hero and Details backdrops: [`HERO_ARTWORK_WIDTH`] x [`HERO_ARTWORK_HEIGHT`].
    Hero,
    /// Title logo wordmarks: [`LOGO_ARTWORK_WIDTH`] x [`LOGO_ARTWORK_HEIGHT`].
    Logo,
    /// Details episode thumbnails: [`EPISODE_THUMB_WIDTH`] x [`EPISODE_THUMB_HEIGHT`].
    EpisodeThumb,
    /// Cast portraits: [`AVATAR_ARTWORK_WIDTH`] x [`AVATAR_ARTWORK_HEIGHT`].
    Avatar,
    /// A repository, plugin, or live-channel icon: [`ICON_ARTWORK_WIDTH`] x [`ICON_ARTWORK_HEIGHT`].
    Icon,
}

impl ArtworkSize {
    /// Every size variant (for forgetting all cached variants of a URL).
    pub(crate) const ALL: [Self; 7] = [
        Self::Tile,
        Self::Full,
        Self::Hero,
        Self::Logo,
        Self::EpisodeThumb,
        Self::Avatar,
        Self::Icon,
    ];

    /// The widest this size is decoded.
    pub fn max_width(self) -> u32 {
        self.max_bounds().0
    }

    /// The tallest this size is decoded.
    pub fn max_height(self) -> u32 {
        self.max_bounds().1
    }

    /// Maximum `(width, height)` in pixels for this size.
    pub fn max_bounds(self) -> (u32, u32) {
        match self {
            Self::Tile => (TILE_ARTWORK_WIDTH, TILE_ARTWORK_HEIGHT),
            Self::Full => (MAX_ARTWORK_WIDTH, MAX_ARTWORK_HEIGHT),
            Self::Hero => (HERO_ARTWORK_WIDTH, HERO_ARTWORK_HEIGHT),
            Self::Logo => (LOGO_ARTWORK_WIDTH, LOGO_ARTWORK_HEIGHT),
            Self::EpisodeThumb => (EPISODE_THUMB_WIDTH, EPISODE_THUMB_HEIGHT),
            Self::Avatar => (AVATAR_ARTWORK_WIDTH, AVATAR_ARTWORK_HEIGHT),
            Self::Icon => (ICON_ARTWORK_WIDTH, ICON_ARTWORK_HEIGHT),
        }
    }

    /// The key a decoded image of this size is kept under: the plain address for `Full`, so the
    /// sizes of one address never answer each other.
    pub(crate) fn cache_key(self, url: &str) -> String {
        match self {
            Self::Tile => format!("tile|{url}"),
            Self::Full => url.to_owned(),
            Self::Hero => format!("hero|{url}"),
            Self::Logo => format!("logo|{url}"),
            Self::EpisodeThumb => format!("ep|{url}"),
            Self::Avatar => format!("avatar|{url}"),
            Self::Icon => format!("icon|{url}"),
        }
    }
}

/// Pixel layout of a [`DecodedArtwork`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PixelFormat {
    /// 8-bit RGB (3 bytes per pixel) for opaque images such as JPEGs.
    Rgb8,
    /// 8-bit RGBA (4 bytes per pixel) for images with an alpha channel.
    Rgba8,
}

impl PixelFormat {
    /// Bytes stored for each pixel in this format.
    pub fn bytes_per_pixel(self) -> usize {
        match self {
            Self::Rgb8 => 3,
            Self::Rgba8 => 4,
        }
    }
}

/// A decoded poster, row after row, in [`PixelFormat::Rgb8`] (opaque) or [`PixelFormat::Rgba8`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecodedArtwork {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// Whether `pixels` are 3-byte RGB8 or 4-byte RGBA8.
    pub format: PixelFormat,
    /// `width * height * format.bytes_per_pixel()` bytes.
    pub pixels: Vec<u8>,
}

impl DecodedArtwork {
    /// Memory the pixels take.
    pub fn byte_size(&self) -> usize {
        self.pixels.len()
    }
}

/// Decodes `bytes` (JPEG, PNG, WebP or GIF) and shrinks it to [`MAX_ARTWORK_WIDTH`] x
/// [`MAX_ARTWORK_HEIGHT`].
pub fn decode_artwork(bytes: &[u8]) -> Result<DecodedArtwork, ArtworkError> {
    decode_artwork_bounds(bytes, MAX_ARTWORK_WIDTH, MAX_ARTWORK_HEIGHT)
}

/// Decodes `bytes` and shrinks it to fit within `max_width` (never enlarges).
pub fn decode_artwork_to(bytes: &[u8], max_width: u32) -> Result<DecodedArtwork, ArtworkError> {
    decode_artwork_bounds(bytes, max_width, u32::MAX)
}

/// Decodes `bytes` and shrinks it to fit within `max_width` x `max_height` while keeping aspect
/// ratio (never enlarges). Opaque images decode to RGB8; images with alpha stay RGBA8.
pub fn decode_artwork_bounds(
    bytes: &[u8],
    max_width: u32,
    max_height: u32,
) -> Result<DecodedArtwork, ArtworkError> {
    let mut reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|error| ArtworkError::Decode(error.to_string()))?;
    reader.limits(decode_limits());
    let image = reader
        .decode()
        .map_err(|error| ArtworkError::Decode(error.to_string()))?;
    let (target_w, target_h) = fit_within(image.width(), image.height(), max_width, max_height);
    let resized = if target_w < image.width() || target_h < image.height() {
        image.thumbnail_exact(target_w, target_h)
    } else {
        image
    };
    Ok(into_decoded(resized))
}

fn decode_limits() -> Limits {
    let mut limits = Limits::default();
    limits.max_alloc = Some(MAX_DECODE_ALLOC_BYTES);
    limits
}

fn into_decoded(image: image::DynamicImage) -> DecodedArtwork {
    if image.color().has_alpha() {
        let rgba = image.into_rgba8();
        DecodedArtwork {
            width: rgba.width(),
            height: rgba.height(),
            format: PixelFormat::Rgba8,
            pixels: rgba.into_raw(),
        }
    } else {
        let rgb = image.into_rgb8();
        DecodedArtwork {
            width: rgb.width(),
            height: rgb.height(),
            format: PixelFormat::Rgb8,
            pixels: rgb.into_raw(),
        }
    }
}

/// Dimensions that fit `(width, height)` inside `(max_width, max_height)` keeping aspect ratio,
/// never enlarging and never returning zero.
fn fit_within(width: u32, height: u32, max_width: u32, max_height: u32) -> (u32, u32) {
    let (mut w, mut h) = (width.max(1), height.max(1));
    if w > max_width.max(1) {
        h = scaled_side(h, max_width.max(1), w);
        w = max_width.max(1);
    }
    if h > max_height.max(1) {
        w = scaled_side(w, max_height.max(1), h);
        h = max_height.max(1);
    }
    (w, h)
}

/// `side * target / other`, clamped to `[1, u32::MAX]`.
fn scaled_side(side: u32, target: u32, other: u32) -> u32 {
    let scaled = u64::from(side) * u64::from(target) / u64::from(other.max(1));
    u32::try_from(scaled).unwrap_or(u32::MAX).max(1)
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use super::*;

    fn rgba_png(width: u32, height: u32) -> Vec<u8> {
        let image = image::RgbaImage::from_pixel(width, height, image::Rgba([10, 20, 30, 255]));
        let mut bytes = Vec::new();
        image
            .write_to(&mut Cursor::new(&mut bytes), image::ImageFormat::Png)
            .expect("encode");
        bytes
    }

    fn rgb_jpeg(width: u32, height: u32) -> Vec<u8> {
        let image = image::RgbImage::from_pixel(width, height, image::Rgb([10, 20, 30]));
        let mut bytes = Vec::new();
        image
            .write_to(&mut Cursor::new(&mut bytes), image::ImageFormat::Jpeg)
            .expect("encode");
        bytes
    }

    #[test]
    fn decode_artwork_wide_image_is_shrunk_keeping_aspect() {
        let decoded = decode_artwork(&rgba_png(720, 1080)).expect("decode");
        assert_eq!((decoded.width, decoded.height), (360, 540));
        assert_eq!(decoded.format, PixelFormat::Rgba8);
        assert_eq!(decoded.byte_size(), 360 * 540 * 4);
    }

    #[test]
    fn decode_artwork_opaque_jpeg_decodes_to_rgb8_saving_25_percent() {
        let decoded = decode_artwork(&rgb_jpeg(720, 1080)).expect("decode");
        assert_eq!((decoded.width, decoded.height), (360, 540));
        assert_eq!(decoded.format, PixelFormat::Rgb8);
        assert_eq!(decoded.byte_size(), 360 * 540 * 3);
    }

    #[test]
    fn decode_artwork_bounds_caps_height_on_portrait_hero_fallback() {
        let (max_w, max_h) = ArtworkSize::Hero.max_bounds();
        let decoded = decode_artwork_bounds(&rgb_jpeg(1280, 1920), max_w, max_h).expect("decode");
        assert_eq!((decoded.width, decoded.height), (480, 720));
        assert!(decoded.height <= HERO_ARTWORK_HEIGHT);
        assert!(decoded.byte_size() < 1_100_000, "far below 9.8 MiB");
    }

    #[test]
    fn decode_artwork_small_image_is_kept() {
        let decoded = decode_artwork(&rgba_png(100, 150)).expect("decode");
        assert_eq!((decoded.width, decoded.height), (100, 150));
        assert_eq!(decoded.pixels.get(..4), Some(&[10, 20, 30, 255][..]));
    }

    #[test]
    fn decode_artwork_html_error_page_is_a_decode_error() {
        let page = b"<html><body>Forbidden</body></html>";
        assert!(matches!(decode_artwork(page), Err(ArtworkError::Decode(_))));
    }

    #[test]
    fn decode_artwork_truncated_image_is_a_decode_error() {
        let whole = rgba_png(400, 600);
        let truncated = whole.get(..whole.len() / 2).expect("half");
        assert!(matches!(
            decode_artwork(truncated),
            Err(ArtworkError::Decode(_))
        ));
    }

    #[test]
    fn decode_artwork_to_shrinks_to_the_width_asked_for() {
        let decoded = decode_artwork_to(&rgba_png(720, 1080), 240).expect("decode");
        assert_eq!((decoded.width, decoded.height), (240, 360));
        assert_eq!(decoded.byte_size(), 240 * 360 * 4);
    }

    #[test]
    fn episode_thumb_and_avatar_are_smaller_than_tile_and_full() {
        assert_eq!(
            ArtworkSize::EpisodeThumb.max_bounds(),
            (EPISODE_THUMB_WIDTH, EPISODE_THUMB_HEIGHT)
        );
        assert_eq!(
            ArtworkSize::Avatar.max_bounds(),
            (AVATAR_ARTWORK_WIDTH, AVATAR_ARTWORK_HEIGHT)
        );
        assert!(ArtworkSize::Avatar.max_width() < ArtworkSize::Tile.max_width());
        assert!(ArtworkSize::EpisodeThumb.max_width() < ArtworkSize::Full.max_width());
        let avatar = decode_artwork_bounds(
            &rgb_jpeg(400, 600),
            ArtworkSize::Avatar.max_width(),
            ArtworkSize::Avatar.max_height(),
        )
        .expect("avatar");
        assert_eq!((avatar.width, avatar.height), (85, 128));
    }

    #[test]
    fn every_artwork_size_has_a_unique_cache_key() {
        let url = "https://img.test/a.jpg";
        let keys: std::collections::HashSet<String> = ArtworkSize::ALL
            .iter()
            .map(|size| size.cache_key(url))
            .collect();
        assert_eq!(keys.len(), ArtworkSize::ALL.len());
        assert_eq!(ArtworkSize::Full.cache_key(url), url);
    }

    #[test]
    fn fit_within_never_returns_zero() {
        assert_eq!(fit_within(10_000, 1, 360, 540), (360, 1));
        assert_eq!(fit_within(1, 10_000, 360, 540), (1, 540));
    }
}
