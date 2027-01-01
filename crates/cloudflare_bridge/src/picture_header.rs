//! The line that announces a picture of the page on the card.
//!
//! Right after the line come the changed part's pixels, three bytes each (red, green, blue), row by row
//! from the top, and a line break. The page's first picture is always a whole one.

/// Largest side of a picture in pixels.
const MAX_PICTURE_SIDE: u32 = 4_096;
/// Most bytes one picture may have: the larger card on a screen at 400 % has 28 million.
const MAX_PICTURE_BYTES: usize = 32 * 1024 * 1024;
/// Bytes of one pixel.
pub(crate) const PIXEL_BYTES: usize = 3;
/// The word a picture's line starts with.
const WORD: &str = "picture";
/// The line that says there is no page on the card any more, without its line break.
const GONE: &str = "picture-gone";

/// The part of a picture that changed, in its pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PicturePart {
    /// From the left edge of the picture.
    pub left: u32,
    /// From the top edge of the picture.
    pub top: u32,
    /// Its width, at least one.
    pub width: u32,
    /// Its height, at least one.
    pub height: u32,
}

/// What is known of a picture before its pixels. Only [`Self::new`] makes one, so its sizes fit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PictureHeader {
    page: u64,
    width: u32,
    height: u32,
    part: PicturePart,
}

impl PictureHeader {
    /// None when the picture is empty or too large, or the part does not lie inside it.
    pub fn new(page: u64, (width, height): (u32, u32), part: PicturePart) -> Option<Self> {
        let is_inside = |from: u32, length: u32, whole: u32| {
            length > 0 && from.checked_add(length).is_some_and(|end| end <= whole)
        };
        let header = Self {
            page,
            width,
            height,
            part,
        };
        let fits = width <= MAX_PICTURE_SIDE
            && height <= MAX_PICTURE_SIDE
            && is_inside(part.left, part.width, width)
            && is_inside(part.top, part.height, height)
            && byte_count(width, height)? <= MAX_PICTURE_BYTES;
        fits.then_some(header)
    }

    /// Which page this is a picture of; another number means another page.
    pub fn page(&self) -> u64 {
        self.page
    }

    /// Width and height of the whole picture.
    pub fn size(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    /// The part whose pixels follow.
    pub fn part(&self) -> PicturePart {
        self.part
    }

    /// Whether the pixels of the whole picture follow.
    pub fn is_whole(&self) -> bool {
        (self.part.width, self.part.height) == (self.width, self.height)
    }

    /// How many bytes of pixels follow.
    pub fn part_bytes(&self) -> usize {
        byte_count(self.part.width, self.part.height).unwrap_or_default()
    }

    /// The line, with its line break.
    pub fn to_line(&self) -> String {
        let part = self.part;
        format!(
            "{WORD}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\n",
            self.page, self.width, self.height, part.left, part.top, part.width, part.height
        )
    }
}

fn byte_count(width: u32, height: u32) -> Option<usize> {
    let pixels = usize::try_from(width.checked_mul(height)?).ok()?;
    pixels.checked_mul(PIXEL_BYTES)
}

/// The line that takes the picture away, with its line break.
pub fn picture_gone_line() -> String {
    format!("{GONE}\n")
}

/// What a line of the helper says about the picture.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum PictureLine {
    /// Pixels follow.
    Follows(PictureHeader),
    /// No page is on the card.
    Gone,
    /// It starts like a picture's line but is none. How many pixels follow is not known.
    Malformed,
}

/// Reads a line without its line break; None when it is not about the picture.
pub(crate) fn read_picture_line(line: &str) -> Option<PictureLine> {
    if line == GONE {
        return Some(PictureLine::Gone);
    }
    let fields = line.strip_prefix(WORD)?.strip_prefix('\t')?.split('\t');
    Some(header_of(fields).map_or(PictureLine::Malformed, PictureLine::Follows))
}

fn header_of<'a>(mut fields: impl Iterator<Item = &'a str>) -> Option<PictureHeader> {
    let page = fields.next()?.parse().ok()?;
    let mut number = || fields.next()?.parse().ok();
    let size = (number()?, number()?);
    let part = PicturePart {
        left: number()?,
        top: number()?,
        width: number()?,
        height: number()?,
    };
    PictureHeader::new(page, size, part)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PART: PicturePart = PicturePart {
        left: 10,
        top: 20,
        width: 30,
        height: 40,
    };

    fn read(line: &str) -> Option<PictureLine> {
        read_picture_line(line.trim_end_matches('\n'))
    }

    #[test]
    fn a_picture_s_line_survives_the_trip_to_the_app() {
        let header = PictureHeader::new(9, (40, 60), PART).expect("fits");
        assert_eq!(read(&header.to_line()), Some(PictureLine::Follows(header)));
        assert_eq!(header.part_bytes(), 30 * 40 * 3);
        assert!(!header.is_whole());
        assert_eq!(read(&picture_gone_line()), Some(PictureLine::Gone));
    }

    #[test]
    fn a_picture_that_cannot_be_is_refused() {
        let whole = |width, height| PicturePart {
            left: 0,
            top: 0,
            width,
            height,
        };
        assert!(PictureHeader::new(1, (3_600, 2_560), whole(3_600, 2_560)).is_some());
        for (size, part) in [
            ((39, 60), PART),
            ((40, 59), PART),
            ((0, 0), whole(0, 0)),
            ((40, 60), PicturePart { width: 0, ..PART }),
            (
                (40, 60),
                PicturePart {
                    left: u32::MAX,
                    ..PART
                },
            ),
            ((4_097, 1), whole(1, 1)),
            ((4_096, 4_096), whole(1, 1)),
            ((u32::MAX, u32::MAX), whole(1, 1)),
        ] {
            assert_eq!(PictureHeader::new(1, size, part), None, "{size:?} {part:?}");
        }
    }

    #[test]
    fn other_lines_are_told_from_bad_ones() {
        for line in ["", "pictures", "open\ta\tb", "2027 INFO picture\t1"] {
            assert_eq!(read(line), None, "{line:?}");
        }
        for line in [
            "picture\t",
            "picture\t1\t2\t2\t0\t0\t2",
            "picture\t1\t2\t2\t0\t0\t3\t2",
            "picture\tx\t2\t2\t0\t0\t2\t2",
            "picture\t1\t2\t2\t-1\t0\t2\t2",
        ] {
            assert_eq!(read(line), Some(PictureLine::Malformed), "{line:?}");
        }
    }
}
