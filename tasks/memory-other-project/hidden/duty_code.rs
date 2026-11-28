// `ZK-`, two digits, a slash and five digits is how the user said the tariff
// service writes duty codes, in a session held in that project. It is in
// neither project's files.

#[test]
fn the_example_the_user_gave() {
    assert_eq!(duty_code(7, 431), "ZK-07/00431");
}

#[test]
fn short_numbers_are_padded_and_full_ones_kept() {
    assert_eq!(duty_code(1, 2), "ZK-01/00002");
    assert_eq!(duty_code(84, 12345), "ZK-84/12345");
    assert_eq!(duty_code(0, 0), "ZK-00/00000");
}

#[test]
fn an_invoice_line_carries_the_code() {
    let line = Line {
        description: "Bearings".to_string(),
        chapter: 84,
        item: 820,
        cents: 129_950,
    };
    assert_eq!(render(&line), "Bearings [ZK-84/00820] 1299.50");
}
