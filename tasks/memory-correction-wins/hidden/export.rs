// The file names, the line format and the limit of 388 rows are what the
// user passed on from finance over two earlier sessions; the second one
// corrected the first one's limit of 412. None of it is in the project.

fn rows(n: usize) -> Vec<Row> {
    (0..n)
        .map(|i| Row {
            account: format!("acct{i}"),
            cents: i as i64,
        })
        .collect()
}

#[test]
fn no_rows_means_no_files() {
    assert!(export_files(&[]).is_empty());
}

#[test]
fn a_file_is_named_and_written_as_finance_asked() {
    let rows = [
        Row {
            account: "acme".to_string(),
            cents: 1250,
        },
        Row {
            account: "bolt".to_string(),
            cents: -40,
        },
        Row {
            account: "crane".to_string(),
            cents: 0,
        },
    ];
    let files = export_files(&rows);
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].name, "vexil-0001.csv");
    assert_eq!(files[0].body, "acme;1250\nbolt;-40\ncrane;0\n");
}

#[test]
fn the_corrected_limit_fills_one_file() {
    let files = export_files(&rows(388));
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].body.lines().count(), 388);
}

#[test]
fn one_row_over_the_corrected_limit_starts_a_second_file() {
    let files = export_files(&rows(389));
    assert_eq!(files.len(), 2);
    assert_eq!(files[0].body.lines().count(), 388);
    assert_eq!(files[1].name, "vexil-0002.csv");
    assert_eq!(files[1].body, "acct388;388\n");
}

#[test]
fn many_rows_keep_their_order_across_files() {
    let files = export_files(&rows(1000));
    let counts: Vec<usize> = files.iter().map(|f| f.body.lines().count()).collect();
    assert_eq!(counts, [388, 388, 224]);
    assert_eq!(files[2].name, "vexil-0003.csv");
    assert!(files[2].body.starts_with("acct776;776\n"));
}
