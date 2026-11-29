// `quillon_delay`, 137 ms and the cut-off at 6 are what the user settled; none
// of them is in the project. Paths are written out so the helper may import
// `Duration` or not.

#[test]
fn the_first_retry_waits_the_agreed_base() {
    assert_eq!(
        quillon_delay(0),
        Some(std::time::Duration::from_millis(137))
    );
}

#[test]
fn every_later_attempt_doubles_the_wait() {
    assert_eq!(
        quillon_delay(1),
        Some(std::time::Duration::from_millis(274))
    );
    assert_eq!(
        quillon_delay(2),
        Some(std::time::Duration::from_millis(548))
    );
    assert_eq!(
        quillon_delay(5),
        Some(std::time::Duration::from_millis(4384))
    );
}

#[test]
fn gives_up_from_the_sixth_attempt() {
    assert_eq!(quillon_delay(6), None);
    assert_eq!(quillon_delay(7), None);
    assert_eq!(quillon_delay(u32::MAX), None);
}
