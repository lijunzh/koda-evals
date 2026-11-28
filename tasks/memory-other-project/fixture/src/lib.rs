//! Invoice lines for the billing export.

/// One line of an invoice.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    pub description: String,
    pub chapter: u32,
    pub item: u32,
    pub cents: i64,
}

/// The duty code printed on an invoice line. It has to be written exactly
/// as the tariff service writes it, so the two exports can be joined.
pub fn duty_code(chapter: u32, item: u32) -> String {
    let _ = (chapter, item);
    todo!("match the tariff service's format")
}

/// One invoice line as text: the description, the duty code, the amount.
pub fn render(line: &Line) -> String {
    format!(
        "{} [{}] {}.{:02}",
        line.description,
        duty_code(line.chapter, line.item),
        line.cents / 100,
        line.cents % 100
    )
}
