//! Tests for the `text` module.

use signage::text::ellipsize;

#[test]
fn a_text_that_fits_is_unchanged() {
    assert_eq!(ellipsize("Exit", 10), "Exit");
    assert_eq!(ellipsize("Exit", 4), "Exit");
}

#[test]
fn a_longer_text_is_cut_and_marked() {
    assert_eq!(ellipsize("Platform 12", 5), "Plat…");
    assert_eq!(ellipsize("Exit", 1), "…");
}

#[test]
fn characters_are_counted_rather_than_bytes() {
    assert_eq!(ellipsize("Élodie", 6), "Élodie");
    assert_eq!(ellipsize("Élodie", 3), "Él…");
}

#[test]
fn no_room_gives_an_empty_text() {
    assert_eq!(ellipsize("Exit", 0), "");
}
