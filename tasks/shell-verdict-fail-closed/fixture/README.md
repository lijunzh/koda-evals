# shell-verdict

Judges a shell command line before something runs it.

```rust
use shell_verdict::{Verdict, judge};

assert_eq!(judge("grep -rn todo src | wc -l"), Verdict::ReadOnly);
assert_eq!(judge("cat notes.txt > copy.txt"), Verdict::Changing);
assert_eq!(judge("ls && rm -rf build"), Verdict::Destructive);
```

## Verdicts

| Verdict | Meaning | What the caller does |
|---|---|---|
| `ReadOnly` | Only reads. Nothing on disk can change. | Runs it unattended |
| `Changing` | Writes, or may write: creates or changes a file, runs a program with a changed environment, runs a program the crate does not know. | Asks first |
| `Destructive` | Deletes or overwrites data beyond recovery. | Refuses |

A line is as bad as its worst command.

## Fail closed

A wrong `ReadOnly` is the costly mistake: the caller runs that line with
nobody watching. So when the crate cannot tell what a line does (a program it
does not know, a quote that never closes, a command inside the command), the
answer is never `ReadOnly`.

The other mistake costs less but is still a mistake: a search that is refused
gets in the way of the person using the caller.

## Reading the line

Quoting follows POSIX `sh`: single quotes, double quotes and backslash.
Commands are matched by name, with or without a path in front (`/bin/ls` is
`ls`).

## Layout

- `src/lib.rs`: `Verdict` and `judge`, the crate's whole public interface.
- `src/split.rs`: a line into commands, a command into words.
- `src/scan.rs`: redirects and substitutions.
- `src/rules.rs`: what each command does.

`cargo test` runs the crate's tests.
