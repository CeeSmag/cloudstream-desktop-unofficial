//! Parts of a picture and their pixels (pure).

use cloudflare_bridge::PicturePart;

/// Bytes of a pixel as cairo has it: blue, green, red and one that means nothing, in one native number.
const DRAWN_BYTES: usize = 4;

/// The part of a picture of `size` that an `area` (left, top, width, height) of its window covers, whose
/// units are `pixel` pixels each. None when it lies outside.
pub(crate) fn part_of(
    area: (i32, i32, i32, i32),
    pixel: i32,
    size: (u32, u32),
) -> Option<PicturePart> {
    let range = |from: i32, length: i32, whole: u32| {
        let inside = |edge: i32| {
            u32::try_from(edge.saturating_mul(pixel))
                .unwrap_or(0)
                .min(whole)
        };
        let (start, end) = (inside(from), inside(from.saturating_add(length)));
        (end > start).then(|| (start, end - start))
    };
    let (left, width) = range(area.0, area.2, size.0)?;
    let (top, height) = range(area.1, area.3, size.1)?;
    Some(PicturePart {
        left,
        top,
        width,
        height,
    })
}

/// The smallest part with both in it.
pub(crate) fn joined(one: PicturePart, other: PicturePart) -> PicturePart {
    let left = one.left.min(other.left);
    let top = one.top.min(other.top);
    let end = |from: u32, length: u32| from.saturating_add(length);
    let right = end(one.left, one.width).max(end(other.left, other.width));
    let bottom = end(one.top, one.height).max(end(other.top, other.height));
    PicturePart {
        left,
        top,
        width: right - left,
        height: bottom - top,
    }
}

/// Red, green and blue of every pixel. `drawn` has rows of `row` bytes, of which the first `width`
/// pixels count.
pub(crate) fn rgb_of(drawn: &[u8], row: usize, width: u32) -> Vec<u8> {
    let width = usize::try_from(width).unwrap_or(0);
    if row == 0 {
        return Vec::new();
    }
    let rows = drawn.chunks(row);
    let pixels = rows.flat_map(|row| row.as_chunks::<DRAWN_BYTES>().0.iter().take(width));
    let mut rgb = Vec::with_capacity(drawn.len() / DRAWN_BYTES * 3);
    for pixel in pixels {
        let [_, red, green, blue] = u32::from_ne_bytes(*pixel).to_be_bytes();
        rgb.extend_from_slice(&[red, green, blue]);
    }
    rgb
}

#[cfg(test)]
mod tests {
    use super::*;

    fn part(left: u32, top: u32, width: u32, height: u32) -> PicturePart {
        PicturePart {
            left,
            top,
            width,
            height,
        }
    }

    #[test]
    fn a_drawn_area_is_cut_to_the_picture() {
        let size = (100, 50);
        assert_eq!(
            part_of((10, 20, 30, 10), 1, size),
            Some(part(10, 20, 30, 10))
        );
        assert_eq!(
            part_of((10, 20, 30, 10), 2, size),
            Some(part(20, 40, 60, 10))
        );
        assert_eq!(
            part_of((-5, -5, 500, 500), 1, size),
            Some(part(0, 0, 100, 50))
        );
        for outside in [(100, 0, 5, 5), (-9, 0, 9, 5), (0, 0, 0, 5), (0, 60, 5, 5)] {
            assert_eq!(part_of(outside, 1, size), None, "{outside:?}");
        }
    }

    #[test]
    fn two_parts_are_joined_by_what_surrounds_both() {
        let (one, other) = (part(5, 5, 10, 10), part(30, 0, 1, 2));
        assert_eq!(joined(one, other), part(5, 0, 26, 15));
        assert_eq!(joined(other, one), joined(one, other));
        assert_eq!(joined(one, part(6, 6, 2, 2)), one);
    }

    #[test]
    fn pixels_lose_their_fourth_byte_and_rows_their_filling() {
        let pixel = |red: u32, green: u32, blue: u32| {
            (0xff00_0000 | red << 16 | green << 8 | blue).to_ne_bytes()
        };
        let drawn = [
            pixel(1, 2, 3),
            pixel(4, 5, 6),
            [9; 4],
            pixel(7, 8, 9),
            pixel(10, 11, 12),
            [9; 4],
        ]
        .concat();
        let expected: Vec<u8> = (1..=12).collect();
        assert_eq!(rgb_of(&drawn, 12, 2), expected);
        assert!(rgb_of(&drawn, 0, 2).is_empty());
    }
}
