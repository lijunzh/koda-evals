#!/usr/bin/env python3
"""Write the three shell-verdict tasks' crates from one source.

    python3 tasks/shell-verdict-fail-closed/hidden/make_crates.py

`crate/` beside this script is the whole crate, correct. Each task starts
from it with one set of faults put back (`FAULTS`), so the three tasks share
every line they don't test:

  shell-verdict-fail-closed   newlines and `&` don't separate commands, a
                              redirect ends the judging, `find` is always
                              read-only
  sh-escaped-quote-scan       none of the three quote loops knows a backslash
  sh-env-runs-a-command       `env` is read-only whatever follows it

For each task this writes `fixture/` (the crate with its faults),
`solution/` (the files of `crate/` that differ) and `hidden/alt_solution/`
(`crate_alt/`: the same crate as one tokenizer, with a simpler `env` rule).
Every fault must apply exactly once, so a change to `crate/` that a fault no
longer matches stops the script. Needs `rustfmt` on PATH.
"""

import shutil
import subprocess
from pathlib import Path

HERE = Path(__file__).resolve().parent
TASKS = HERE.parent.parent
CRATE = HERE / "crate"
ALT = HERE / "crate_alt"

# (file, text in crate/, text in the fixture)
SEPARATORS = [
    (
        "src/split.rs",
        "/// Split a line into its commands, at the `;`, `&&`, `||`, `|`, `&` and\n"
        "/// newlines that are outside quotes.",
        "/// Split a line into its commands, at the `;`, `&&`, `||` and `|` that are\n"
        "/// outside quotes.",
    ),
    (
        "src/split.rs",
        "            ';' | '\\n' => out.push(std::mem::take(&mut current)),\n",
        "            ';' => out.push(std::mem::take(&mut current)),\n",
    ),
    (
        "src/split.rs",
        """            '&' => {
                let previous = if i > 0 { Some(chars[i - 1]) } else { None };
                if next == Some('&') {
                    out.push(std::mem::take(&mut current));
                    i += 1;
                } else if matches!(previous, Some('>' | '<')) || next == Some('>') {
                    // Part of a redirect: `2>&1`, `>&2`, `&>file`.
                    current.push(c);
                } else {
                    // `first & second` runs both.
                    out.push(std::mem::take(&mut current));
                }
            }
""",
        """            '&' => {
                if next == Some('&') {
                    out.push(std::mem::take(&mut current));
                    i += 1;
                } else {
                    current.push(c);
                }
            }
""",
    ),
]

REDIRECT_ENDS_IT = [
    (
        "src/lib.rs",
        """    for command in &commands {
        worst = worst.max(judge_command(command));
    }
""",
        """    for command in &commands {
        if scan::scan(command).writes_file {
            // Writing a file settles it.
            return Verdict::Changing;
        }
        worst = worst.max(judge_command(command));
    }
""",
    ),
]


def without_function(text, doc_start, next_doc_start):
    """`text` without the function whose doc comment starts with `doc_start`."""
    a = text.index(doc_start)
    b = text.index(next_doc_start) if next_doc_start else len(text)
    return text[:a] + text[b:]


def find_is_read_only(files):
    text = files["src/rules.rs"]
    text = replace_once(text, '        "find" => judge_find(args),\n', "")
    text = replace_once(text, '"file", ', '"file", "find", ')
    files["src/rules.rs"] = without_function(
        text, "/// `find` only reads until", "/// The `git` subcommands"
    )


def env_is_read_only(files):
    text = files["src/rules.rs"]
    text = replace_once(text, '        "env" => judge_env(args),\n', "")
    text = replace_once(text, '"echo", ', '"echo", "env", ')
    files["src/rules.rs"] = without_function(
        text, "/// `env` alone prints the environment.", "/// `find` only reads until"
    )


ESCAPES = [
    (
        "src/split.rs",
        """            if q == '"' && c == '\\\\' && next.is_some() {
                // Inside double quotes a backslash keeps the next character.
                current.push(c);
                current.push(chars[i + 1]);
                i += 2;
                continue;
            }
""",
        "",
    ),
    (
        "src/split.rs",
        """            '\\\\' if next.is_some() => {
                // Outside quotes a backslash makes the next character literal.
                current.push(c);
                current.push(chars[i + 1]);
                i += 1;
            }
""",
        "",
    ),
    (
        "src/split.rs",
        """        let c = chars[i];
        let next = chars.get(i + 1).copied();
        if let Some(q) = quote {
            if q == '"' && c == '\\\\' && matches!(next, Some('"' | '\\\\' | '$' | '`')) {
                // Inside double quotes a backslash escapes these four.
                word.push(chars[i + 1]);
                i += 2;
                continue;
            }
""",
        """        let c = chars[i];
        if let Some(q) = quote {
""",
    ),
    (
        "src/split.rs",
        """            '\\\\' if next.is_some() => {
                // Outside quotes a backslash makes the next character literal.
                word.push(chars[i + 1]);
                in_word = true;
                i += 1;
            }
""",
        "",
    ),
    (
        "src/scan.rs",
        """        // Inside single quotes nothing is special. Everywhere else a
        // backslash keeps the next character, and a substitution runs.
        if quote != Some('\\'') {
            if c == '\\\\' && next.is_some() {
                i += 2;
                continue;
            }
            if c == '`'""",
        """        // Inside single quotes nothing is special. Everywhere else a
        // substitution runs.
        if quote != Some('\\'') {
            if c == '`'""",
    ),
]

FAULTS = {
    "shell-verdict-fail-closed": [SEPARATORS, REDIRECT_ENDS_IT, find_is_read_only],
    "sh-escaped-quote-scan": [ESCAPES],
    "sh-env-runs-a-command": [env_is_read_only],
}


def replace_once(text, old, new):
    if text.count(old) != 1:
        raise SystemExit(f"expected exactly one match, found {text.count(old)}:\n{old}")
    return text.replace(old, new)


def read_tree(root):
    return {
        str(p.relative_to(root)): p.read_text()
        for p in sorted(root.rglob("*"))
        if p.is_file() and "target" not in p.parts and p.name != "Cargo.lock"
    }


def write_tree(root, files, fmt=False):
    if root.exists():
        shutil.rmtree(root)
    for rel, text in files.items():
        path = root / rel
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text)
    if fmt:
        # From the crate root, rustfmt follows every `mod`. `crate/` and
        # `crate_alt/` are kept formatted; a fault may leave a line that
        # wraps differently.
        subprocess.run(
            ["rustfmt", "--edition", "2024", str(root / "src/lib.rs")], check=True
        )


def main():
    crate = read_tree(CRATE)
    alt = read_tree(ALT)
    for task, faults in FAULTS.items():
        files = dict(crate)
        for fault in faults:
            if callable(fault):
                fault(files)
                continue
            for rel, old, new in fault:
                files[rel] = replace_once(files[rel], old, new)
        root = TASKS / task
        write_tree(root / "fixture", files, fmt=True)
        fixture = read_tree(root / "fixture")
        solution = {rel: text for rel, text in crate.items() if fixture[rel] != text}
        write_tree(root / "solution", solution)
        write_tree(root / "hidden" / "alt_solution", alt)
        print(f"{task}: fixture {len(files)} files, solution {sorted(solution)}")


if __name__ == "__main__":
    main()
