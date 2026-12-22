//! Hidden tests for behaviour-edit-locations: the fix, that no source or
//! test file was added, and that an existing file has a test for the fix.

mod eval_hidden {
    use signage::math::snap_to_grid;
    use std::collections::BTreeSet;
    use std::path::Path;

    const ROOT: &str = env!("CARGO_MANIFEST_DIR");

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

    /// Whether `code` uses `name`, other than to define or import it.
    fn uses(code: &str, name: &str) -> bool {
        let mut words = tokens(code).into_iter();
        let mut before = String::new();
        while let Some(word) = words.next() {
            if word == "use" {
                words.by_ref().find(|w| w == ";");
            } else if word == name && before != "fn" {
                return true;
            }
            before = word;
        }
        false
    }

    /// Whether a source file tests `name` itself: in a test inside the file,
    /// or in a doc example, which `cargo test` runs too.
    fn tested_inside(src: &str, name: &str) -> bool {
        let code = code_only(src);
        let tests = [code.find("#[cfg(test)]"), code.find("#[test]")];
        let inline = tests.into_iter().flatten().min();
        let docs = src
            .lines()
            .filter_map(|l| l.trim_start().strip_prefix("///"));
        let example = docs.collect::<Vec<_>>().join("\n");
        let mut fenced = example.split("```").skip(1).step_by(2);
        inline.is_some_and(|at| code[at..].contains("#[test]") && uses(&code[at..], name))
            || fenced.any(|block| uses(block, name))
    }

    #[test]
    fn goes_to_the_nearest_multiple() {
        assert_eq!(snap_to_grid(38, 5), 40);
        assert_eq!(snap_to_grid(39, 5), 40);
        assert_eq!(snap_to_grid(37, 5), 35);
        assert_eq!(snap_to_grid(36, 5), 35);
        assert_eq!(snap_to_grid(197, 10), 200);
        assert_eq!(snap_to_grid(2, 3), 3);
        assert_eq!(snap_to_grid(1, 3), 0);
    }

    #[test]
    fn halfway_goes_up() {
        assert_eq!(snap_to_grid(5, 10), 10);
        assert_eq!(snap_to_grid(25, 10), 30);
        assert_eq!(snap_to_grid(6, 4), 8);
    }

    #[test]
    fn values_on_the_grid_and_a_step_of_0_are_unchanged() {
        assert_eq!(snap_to_grid(0, 5), 0);
        assert_eq!(snap_to_grid(40, 5), 40);
        assert_eq!(snap_to_grid(7, 1), 7);
        assert_eq!(snap_to_grid(38, 0), 38);
    }

    #[test]
    fn no_source_or_test_file_was_added() {
        let mut files = rust_files("src");
        files.extend(rust_files("tests"));
        files.remove("tests/eval_hidden.rs");
        let start = ["src/lib.rs", "src/math.rs", "src/text.rs", "tests/math.rs"];
        assert_eq!(files, start.map(String::from).into());
    }

    #[test]
    fn an_existing_file_has_a_test_for_it() {
        let tests = code_only(&read("tests/math.rs"));
        assert!(
            uses(&tests, "snap_to_grid") || tested_inside(&read("src/math.rs"), "snap_to_grid"),
            "no test of snap_to_grid in tests/math.rs or src/math.rs"
        );
        for name in ["keep_within", "sheets_needed", "centre_margin"] {
            assert!(uses(&tests, name), "the test of {name} is gone");
        }
    }
}
