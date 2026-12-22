//! Whole-number helpers for positions on a sheet, in millimetres.

/// `value`, moved to the nearer end of `low..=high` when it's outside.
pub fn keep_within(value: u32, low: u32, high: u32) -> u32 {
    value.max(low).min(high)
}

/// How many sheets of `per_sheet` signs it takes to print `signs` of them.
/// The last sheet may be partly empty. No signs fit on a sheet of 0.
pub fn sheets_needed(signs: u32, per_sheet: u32) -> Option<u32> {
    if per_sheet == 0 {
        return None;
    }
    Some(signs.div_ceil(per_sheet))
}

/// The multiple of `step` nearest to `value`. A value halfway between two
/// multiples goes to the higher one. With a `step` of 0 there is no grid,
/// and `value` comes back unchanged.
pub fn snap_to_grid(value: u32, step: u32) -> u32 {
    if step == 0 {
        return value;
    }
    let past = value % step;
    if past >= step - past {
        value - past + step
    } else {
        value - past
    }
}

/// The margin on each side that centres something `inner` wide in `outer`,
/// rounded down; 0 when it's too wide to fit.
pub fn centre_margin(outer: u32, inner: u32) -> u32 {
    outer.saturating_sub(inner) / 2
}
