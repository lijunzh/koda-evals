//! Text shown under a page.

/// `"Page 2 of 5"`.
pub fn footer(page: usize, pages: usize) -> String {
    format!("Page {page} of {pages}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_the_page_and_the_total() {
        assert_eq!(footer(2, 5), "Page 2 of 5");
    }
}
