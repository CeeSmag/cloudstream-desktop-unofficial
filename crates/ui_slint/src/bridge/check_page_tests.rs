use std::sync::Arc;

use super::*;
use crate::bridge::test_bridge::TestBridge;

fn picture(page: u64) -> PagePicture {
    PagePicture {
        page,
        width: 4,
        height: 2,
        rgb: Arc::new(vec![7; 4 * 2 * 3]),
    }
}

fn input(page: u64, action: PageAction) -> Option<PageInput> {
    Some(PageInput { page, action })
}

#[test]
fn the_pointer_speaks_of_the_page_the_viewer_sees() {
    let mut page = DrawnPage::default();
    assert_eq!(page.point(CheckPointer::Press, (0.5, 0.5)), None, "no page");
    page.show(Some(&picture(3)));
    let middle = PagePoint { x: 2, y: 1 };
    let moved = input(3, PageAction::Move(middle));
    assert_eq!(page.point(CheckPointer::Move, (0.5, 0.5)), moved);
    assert_eq!(
        page.point(CheckPointer::Move, (0.51, 0.5)),
        None,
        "it rests"
    );
    assert_eq!(
        page.point(CheckPointer::Leave, (0.0, 0.0)),
        input(3, PageAction::Leave)
    );
    assert_eq!(page.point(CheckPointer::Move, (0.5, 0.5)), moved, "back");
}

#[test]
fn a_release_belongs_to_the_page_that_was_pressed() {
    let mut page = DrawnPage::default();
    page.show(Some(&picture(3)));
    let middle = PagePoint { x: 2, y: 1 };
    assert_eq!(
        page.point(CheckPointer::Press, (0.5, 0.5)),
        input(3, PageAction::Press(middle))
    );
    page.show(Some(&picture(4)));
    assert_eq!(
        page.point(CheckPointer::Release, (0.5, 0.5)),
        input(3, PageAction::Release(middle))
    );
    assert_eq!(page.point(CheckPointer::Release, (0.5, 0.5)), None, "once");
}

#[test]
fn a_page_that_goes_leaves_the_keyboard_to_the_app() {
    let bridge = TestBridge::new("check_page");
    let (ctx, ui) = (&bridge.ctx, &bridge.ui);
    let card = ui.global::<CheckCardState>();
    show_page(ctx, ui, Some(&picture(1)));
    assert!(card.get_page_shown());
    let size = card.get_page().size();
    assert_eq!((size.width, size.height), (4, 2));
    card.set_page_has_keyboard(true);
    show_page(ctx, ui, Some(&picture(2)));
    assert!(card.get_page_has_keyboard(), "the check goes on");

    ui.set_player_open(true);
    show_page(ctx, ui, None);
    assert!(!card.get_page_shown() && !card.get_page_has_keyboard());
    assert_eq!(card.get_keyboard_back(), 1, "the player has it back");
    show_page(ctx, ui, None);
    assert_eq!(card.get_keyboard_back(), 1, "once");
}
