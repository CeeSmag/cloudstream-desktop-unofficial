//! What the viewer does in a page that the app draws as a picture, and its line for the helper.
//!
//! Every action names the picture's page it was meant for. A page can go while a click is on its way;
//! the click must not land on the next site's page.

use crate::card_placement::MAX_SIDE;

/// One thing the viewer did in the page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PageInput {
    /// The page they saw ([`crate::PictureHeader::page`]).
    pub page: u64,
    /// What they did.
    pub action: PageAction,
}

/// A point in the picture, in its pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PagePoint {
    /// From the left edge.
    pub x: u32,
    /// From the top edge.
    pub y: u32,
}

/// What the viewer can do in the page. Only the main mouse button reaches it: there is no menu of the
/// browser's own to open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PageAction {
    /// The pointer moved here.
    Move(PagePoint),
    /// The pointer left the page.
    Leave,
    /// The main button went down.
    Press(PagePoint),
    /// The main button came up.
    Release(PagePoint),
    /// The wheel turned.
    Wheel {
        /// Where the pointer is.
        at: PagePoint,
        /// How far the page moves to the right, in pixels.
        right: i32,
        /// How far the page moves down, in pixels.
        down: i32,
    },
    /// A key went down or came up.
    Key {
        /// The key.
        key: PageKey,
        /// Shift is held.
        with_shift: bool,
        /// False when it came up.
        is_down: bool,
    },
}

/// A key that means something in a site's check.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(missing_docs)] // the keys' own names
pub enum PageKey {
    Tab,
    Enter,
    Backspace,
    Delete,
    Left,
    Right,
    Up,
    Down,
    Home,
    End,
    PageUp,
    PageDown,
    /// A key that types this.
    Text(char),
}

/// The keys with a name, and that name on the line.
const NAMED_KEYS: [(PageKey, &str); 12] = [
    (PageKey::Tab, "tab"),
    (PageKey::Enter, "enter"),
    (PageKey::Backspace, "backspace"),
    (PageKey::Delete, "delete"),
    (PageKey::Left, "left"),
    (PageKey::Right, "right"),
    (PageKey::Up, "up"),
    (PageKey::Down, "down"),
    (PageKey::Home, "home"),
    (PageKey::End, "end"),
    (PageKey::PageUp, "page-up"),
    (PageKey::PageDown, "page-down"),
];
/// Before the number of a typed character.
const TEXT_MARK: &str = "u+";

impl PageKey {
    fn to_field(self) -> String {
        if let Self::Text(letter) = self {
            return format!("{TEXT_MARK}{:x}", u32::from(letter));
        }
        let named = NAMED_KEYS.iter().find(|(key, _)| *key == self);
        named.map_or_else(String::new, |(_, name)| (*name).to_owned())
    }

    fn from_field(text: &str) -> Option<Self> {
        let Some(number) = text.strip_prefix(TEXT_MARK) else {
            let named = NAMED_KEYS.iter().find(|(_, name)| *name == text);
            return named.map(|(key, _)| *key);
        };
        let letter = char::from_u32(u32::from_str_radix(number, 16).ok()?)?;
        (!letter.is_control()).then_some(Self::Text(letter))
    }
}

impl PagePoint {
    fn to_fields(self) -> String {
        format!("{}\t{}", self.x, self.y)
    }

    fn from_fields<'a>(fields: &mut impl Iterator<Item = &'a str>) -> Option<Self> {
        let mut side = || fields.next()?.parse().ok().filter(|side| *side <= MAX_SIDE);
        Some(Self {
            x: side()?,
            y: side()?,
        })
    }
}

impl PageAction {
    fn to_fields(self) -> String {
        match self {
            Self::Move(at) => format!("move\t{}", at.to_fields()),
            Self::Leave => "leave".to_owned(),
            Self::Press(at) => format!("press\t{}", at.to_fields()),
            Self::Release(at) => format!("release\t{}", at.to_fields()),
            Self::Wheel { at, right, down } => {
                format!("wheel\t{}\t{right}\t{down}", at.to_fields())
            }
            Self::Key {
                key,
                with_shift,
                is_down,
            } => format!(
                "key\t{}\t{}\t{}",
                key.to_field(),
                u8::from(with_shift),
                u8::from(is_down)
            ),
        }
    }

    fn from_fields<'a>(mut fields: impl Iterator<Item = &'a str>) -> Option<Self> {
        Some(match fields.next()? {
            "move" => Self::Move(PagePoint::from_fields(&mut fields)?),
            "leave" => Self::Leave,
            "press" => Self::Press(PagePoint::from_fields(&mut fields)?),
            "release" => Self::Release(PagePoint::from_fields(&mut fields)?),
            "wheel" => Self::Wheel {
                at: PagePoint::from_fields(&mut fields)?,
                right: distance(fields.next()?)?,
                down: distance(fields.next()?)?,
            },
            "key" => Self::Key {
                key: PageKey::from_field(fields.next()?)?,
                with_shift: flag(fields.next()?)?,
                is_down: flag(fields.next()?)?,
            },
            _ => return None,
        })
    }
}

fn flag(text: &str) -> Option<bool> {
    match text {
        "1" => Some(true),
        "0" => Some(false),
        _ => None,
    }
}

fn distance(text: &str) -> Option<i32> {
    let far = text.parse::<i32>().ok()?;
    (far.unsigned_abs() <= MAX_SIDE).then_some(far)
}

impl PageInput {
    /// The fields after the command word, separated by tabs.
    pub(crate) fn to_fields(self) -> String {
        format!("{}\t{}", self.page, self.action.to_fields())
    }

    /// Reads [`Self::to_fields`]; None when a field is missing, unreadable or out of range.
    pub(crate) fn from_fields<'a>(mut fields: impl Iterator<Item = &'a str>) -> Option<Self> {
        Some(Self {
            page: fields.next()?.parse().ok()?,
            action: PageAction::from_fields(fields)?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str) -> Option<PageInput> {
        PageInput::from_fields(text.split('\t'))
    }

    fn key(key: PageKey) -> PageAction {
        PageAction::Key {
            key,
            with_shift: true,
            is_down: false,
        }
    }

    #[test]
    fn everything_the_viewer_does_survives_the_trip_to_the_helper() {
        let at = PagePoint { x: 0, y: MAX_SIDE };
        let mut actions = vec![
            PageAction::Move(at),
            PageAction::Leave,
            PageAction::Press(at),
            PageAction::Release(at),
            PageAction::Wheel {
                at,
                right: -3,
                down: 120,
            },
            key(PageKey::Text(' ')),
            key(PageKey::Text('ع')),
        ];
        actions.extend(NAMED_KEYS.iter().map(|(named, _)| key(*named)));
        for action in actions {
            let input = PageInput { page: 7, action };
            assert_eq!(read(&input.to_fields()), Some(input));
        }
    }

    #[test]
    fn a_line_with_a_bad_field_is_refused() {
        for text in [
            "",
            "7",
            "x\tleave",
            "-1\tleave",
            "7\tdance",
            "7\tmove\t1",
            "7\tpress\t-1\t2",
            "7\tpress\t1\t10001",
            "7\twheel\t1\t2\t3",
            "7\twheel\t1\t2\t3\t-10001",
            "7\twheel\t1\t2\t3\t-2147483648",
            "7\tkey\tescape\t0\t1",
            "7\tkey\ttab\t2\t1",
            "7\tkey\ttab\t0",
            "7\tkey\tu+a\t0\t1",
            "7\tkey\tu+d800\t0\t1",
            "7\tkey\tu+\t0\t1",
        ] {
            assert_eq!(read(text), None, "{text:?}");
        }
    }
}
