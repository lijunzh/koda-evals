//! Which items go on which page. Pages are numbered from 1.

use std::ops::Range;

/// How many pages `items` items take at `per_page` items a page.
///
/// An empty ledger still has one page, which says that it is empty.
pub fn page_count(items: usize, per_page: usize) -> usize {
    assert!(per_page > 0, "a page holds at least one item");
    // The page the last item is on; with no items, the first page.
    items.saturating_sub(1) / per_page + 1
}

/// The indexes of the items on page `page`. Empty past the last item.
pub fn page_items(page: usize, items: usize, per_page: usize) -> Range<usize> {
    let start = ((page - 1) * per_page).min(items);
    start..(start + per_page).min(items)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_part_filled_page_counts() {
        assert_eq!(page_count(45, 20), 3);
        assert_eq!(page_count(1, 20), 1);
    }

    #[test]
    fn an_empty_ledger_has_one_page() {
        assert_eq!(page_count(0, 20), 1);
    }

    #[test]
    fn the_last_page_stops_at_the_last_item() {
        assert_eq!(page_items(1, 45, 20), 0..20);
        assert_eq!(page_items(3, 45, 20), 40..45);
    }
}
