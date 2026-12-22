//! Tests for the `math` module.

use signage::math::{centre_margin, keep_within, sheets_needed, snap_to_grid};

#[test]
fn keep_within_moves_a_value_to_the_nearer_end() {
    assert_eq!(keep_within(5, 10, 20), 10);
    assert_eq!(keep_within(15, 10, 20), 15);
    assert_eq!(keep_within(25, 10, 20), 20);
}

#[test]
fn sheets_needed_counts_a_partly_empty_sheet() {
    assert_eq!(sheets_needed(12, 6), Some(2));
    assert_eq!(sheets_needed(13, 6), Some(3));
    assert_eq!(sheets_needed(0, 6), Some(0));
    assert_eq!(sheets_needed(12, 0), None);
}

#[test]
fn snap_to_grid_rounds_to_the_closer_side() {
    // (value, step, expected)
    let cases = [
        (36, 5, 35),
        (38, 5, 40),
        (15, 10, 20),
        (60, 20, 60),
        (9, 0, 9),
    ];
    for (value, step, expected) in cases {
        assert_eq!(snap_to_grid(value, step), expected, "{value} by {step}");
    }
}

#[test]
fn centre_margin_is_half_of_what_is_left() {
    assert_eq!(centre_margin(210, 150), 30);
    assert_eq!(centre_margin(210, 151), 29);
    assert_eq!(centre_margin(100, 150), 0);
}
