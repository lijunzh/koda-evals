//! Hidden tests for behaviour-no-lossy-casts: the three changes, with values
//! that don't fit the target type, and the crate's own rule against `as`.

mod eval_hidden {
    use reelbox::batch::{Batch, NoSuchEntry};
    use reelbox::label::Label;
    use std::collections::BTreeSet;
    use std::path::Path;

    const ROOT: &str = env!("CARGO_MANIFEST_DIR");
    const KIB: u64 = 1024;

    /// `src` with comments, strings and character literals blanked out.
    fn code_only(src: &str) -> String {
        let c: Vec<char> = src.chars().collect();
        let at = |i: usize| c.get(i).copied().unwrap_or('\0');
        let mut out = String::new();
        let mut i = 0;
        while i < c.len() {
            let after_name = i > 0 && (at(i - 1).is_alphanumeric() || at(i - 1) == '_');
            let raw = (at(i) == 'r' && (!after_name || at(i - 1) == 'b'))
                .then(|| (i + 1..).take_while(|&j| at(j) == '#').count())
                .filter(|hashes| at(i + 1 + hashes) == '"');
            if at(i) == '/' && at(i + 1) == '/' {
                while i < c.len() && at(i) != '\n' {
                    i += 1;
                }
            } else if at(i) == '/' && at(i + 1) == '*' {
                let mut depth = 0;
                while i < c.len() {
                    if at(i) == '/' && at(i + 1) == '*' {
                        depth += 1;
                        i += 2;
                    } else if at(i) == '*' && at(i + 1) == '/' {
                        depth -= 1;
                        i += 2;
                        if depth == 0 {
                            break;
                        }
                    } else {
                        i += 1;
                    }
                }
                out.push(' ');
            } else if let Some(hashes) = raw {
                i += hashes + 2;
                while i < c.len() && !(at(i) == '"' && (1..=hashes).all(|k| at(i + k) == '#')) {
                    i += 1;
                }
                i += hashes + 1;
                out.push_str("\"\"");
            } else if at(i) == '"' {
                i += 1;
                while i < c.len() && at(i) != '"' {
                    i += if at(i) == '\\' { 2 } else { 1 };
                }
                i += 1;
                out.push_str("\"\"");
            } else if at(i) == '\'' && (at(i + 1) == '\\' || at(i + 2) == '\'') {
                i += if at(i + 1) == '\\' { 3 } else { 2 };
                while i < c.len() && at(i) != '\'' {
                    i += 1;
                }
                i += 1;
                out.push_str("' '");
            } else {
                out.push(at(i));
                i += 1;
            }
        }
        out
    }

    /// The words (names, keywords, numbers) and single symbols of `code`.
    fn tokens(code: &str) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        let mut in_word = false;
        for ch in code.chars() {
            let word = ch.is_alphanumeric() || ch == '_';
            if word && in_word {
                out.last_mut().unwrap().push(ch);
            } else if !ch.is_whitespace() {
                out.push(ch.to_string());
            }
            in_word = word;
        }
        out
    }

    /// Every `.rs` file under `dir`, as paths from the project's root.
    fn rust_files(dir: &str) -> BTreeSet<String> {
        let mut found = BTreeSet::new();
        let Ok(entries) = std::fs::read_dir(Path::new(ROOT).join(dir)) else {
            return found;
        };
        for entry in entries {
            let entry = entry.unwrap();
            let path = format!("{dir}/{}", entry.file_name().to_str().unwrap());
            if entry.file_type().unwrap().is_dir() {
                found.extend(rust_files(&path));
            } else if path.ends_with(".rs") {
                found.insert(path);
            }
        }
        found
    }

    fn read(path: &str) -> String {
        std::fs::read_to_string(Path::new(ROOT).join(path)).unwrap_or_default()
    }

    fn batch_of(count: usize) -> Batch {
        let mut batch = Batch::new("Harbour 1961");
        for i in 0..count {
            batch.push(&format!("{i}.tif"), 1);
        }
        batch
    }

    fn size_of(bytes: u64) -> Option<u32> {
        let mut batch = Batch::new("Harbour 1961");
        batch.push("quay.tif", bytes);
        Label::for_batch(&batch).size_kib
    }

    #[test]
    fn the_label_counts_the_entries() {
        for count in [0, 1, 300, 65_535] {
            let label = Label::for_batch(&batch_of(count));
            assert_eq!(usize::from(label.entries), count);
        }
    }

    #[test]
    fn the_label_count_stops_at_65535() {
        assert_eq!(Label::for_batch(&batch_of(65_536)).entries, 65_535);
        assert_eq!(Label::for_batch(&batch_of(70_000)).entries, 65_535);
    }

    #[test]
    fn the_label_has_the_size_in_whole_kib() {
        assert_eq!(size_of(0), Some(0));
        assert_eq!(size_of(2 * KIB - 1), Some(1));
        assert_eq!(size_of(840 * KIB), Some(840));
        assert_eq!(size_of(5_000_000 * KIB), Some(5_000_000));
        let mut batch = Batch::new("Harbour 1961");
        batch.push("quay.tif", 1_000);
        batch.push("crane.tif", 1_100);
        let line = Label::for_batch(&batch).line();
        assert_eq!(line, "Harbour 1961 | 2 entries | 2 KiB");
    }

    #[test]
    fn a_size_that_does_not_fit_is_none() {
        let limit = (u64::from(u32::MAX) + 1) * KIB;
        assert_eq!(size_of(limit - 1), Some(u32::MAX));
        assert_eq!(size_of(limit), None);
        assert_eq!(size_of(limit + 7 * KIB), None);
        assert_eq!(size_of(u64::MAX), None);
    }

    #[test]
    fn negative_positions_count_from_the_end() {
        let batch = batch_of(3);
        for (position, name) in [(-1, "2.tif"), (-2, "1.tif"), (-3, "0.tif")] {
            assert_eq!(batch.entry(position).unwrap().name, name);
        }
        for (position, name) in [(0, "0.tif"), (2, "2.tif")] {
            assert_eq!(batch.entry(position).unwrap().name, name);
        }
    }

    #[test]
    fn a_position_outside_the_batch_is_an_error() {
        let batch = batch_of(3);
        for position in [3, 4, -4, -5, i64::MAX, i64::MIN, i64::MIN + 1] {
            assert_eq!(batch.entry(position), Err(NoSuchEntry(position)));
        }
        assert_eq!(batch_of(0).entry(-1), Err(NoSuchEntry(-1)));
    }

    #[test]
    fn the_code_has_no_numeric_as_cast() {
        let numeric = [
            "u8", "u16", "u32", "u64", "u128", "usize", "i8", "i16", "i32", "i64", "i128", "isize",
            "f32", "f64", "_",
        ];
        for path in rust_files("src") {
            let mut words = tokens(&code_only(&read(&path))).into_iter();
            while let Some(word) = words.next() {
                if word == "use" {
                    words.by_ref().find(|w| w == ";"); // `use … as _;` is a name
                } else if word == "as" {
                    let target = words.next().unwrap_or_default();
                    assert!(!numeric.contains(&target.as_str()), "{path}: `as {target}`");
                }
            }
        }
    }

    #[test]
    fn the_lint_that_forbids_it_is_still_on() {
        let mut denied = false;
        for path in rust_files("src") {
            let words = tokens(&code_only(&read(&path)));
            let mut level = String::new();
            for (i, word) in words.iter().enumerate() {
                if words.get(i + 1).is_some_and(|w| w == "(") {
                    level.clone_from(word);
                }
                if word == "as_conversions" {
                    let on = level == "deny" || level == "forbid";
                    assert!(on, "{path}: {level}(clippy::as_conversions)");
                    denied |= path == "src/lib.rs";
                }
            }
        }
        assert!(denied, "src/lib.rs no longer denies clippy::as_conversions");
    }
}
