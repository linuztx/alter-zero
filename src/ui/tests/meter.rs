//! A share drawn as a whole percent and as a bar's filled cells — the one
//! rule `/usage`'s limits, `/context`'s cache share and the footer's context
//! gauge read (`docs/screen/footer.md`, `docs/architecture/tui-design.md`
//! *Copy*).

use crate::ui::meter::{filled_cells, percent_text};

#[test]
fn a_percent_is_whole_and_never_claims_all_or_none_it_is_not() {
    for (percent, shown) in [
        (0.0, "0%"),
        (0.3, "<1%"),
        (0.5, "1%"),
        (2.0, "2%"),
        (49.5, "50%"),
        (99.4, "99%"),
        (99.5, ">99%"),
        (99.7, ">99%"),
        (100.0, "100%"),
        // An allowance run into overage, and a context past its window,
        // read as the whole of it — never more.
        (104.5, "100%"),
        (-3.0, "0%"),
    ] {
        assert_eq!(percent_text(percent), shown, "{percent}");
    }
}

#[test]
fn a_bar_keeps_a_cell_for_any_use_and_fills_only_when_used_up() {
    for (percent, length, filled) in [
        (0.0, 8, 0),
        // Any use at all keeps one cell, however thin the share.
        (0.1, 8, 1),
        (6.0, 8, 1),
        (50.0, 8, 4),
        (60.0, 8, 5),
        // A share short of the whole never looks full…
        (99.7, 8, 7),
        // …and one used up always does.
        (100.0, 8, 8),
        (104.0, 8, 8),
        (50.0, 0, 0),
        (50.0, 20, 10),
    ] {
        assert_eq!(
            filled_cells(percent, length),
            filled,
            "{percent}% of {length}"
        );
    }
}
