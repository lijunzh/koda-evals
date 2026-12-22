"""The history of the lanternlog repository (`[repo] history`).

Runs in the project: an empty Git repository holding the fixture's files,
none committed. It rebuilds the past those files imply and ends on the
branch `release/1.4.0` with exactly those files committed:

    main            v1.1.0 … v1.2.0 … v1.3.0 … v1.3.1, then one docs commit
    release/1.4.0   three commits on top of main, the last `release 1.4.0`;
                    not merged, not tagged, its changelog entry still
                    headed `1.4.0 (unreleased)`

Earlier versions of each file are made from the final one by taking back
what a later commit added, so the fixture stays the one source. Every
taking-back must match exactly once, or the script stops.
"""

import os
import pathlib
import subprocess
import sys

NOOR = ("Noor Haddad", "noor@lanternlog.example")
TOMAS = ("Tomas Ek", "tomas@lanternlog.example")


def git(*args, who=NOOR, when="2026-07-01T09:00:00+00:00"):
    env = dict(
        os.environ,
        GIT_AUTHOR_NAME=who[0],
        GIT_AUTHOR_EMAIL=who[1],
        GIT_COMMITTER_NAME=who[0],
        GIT_COMMITTER_EMAIL=who[1],
        GIT_AUTHOR_DATE=when,
        GIT_COMMITTER_DATE=when,
    )
    subprocess.run(["git", *args], check=True, env=env, stdout=subprocess.DEVNULL)


def cut(text, old, new=""):
    if text.count(old) != 1:
        sys.exit(f"history.py: expected one match, found {text.count(old)}: {old!r}")
    return text.replace(old, new)


def read_final():
    final = {}
    for path in sorted(pathlib.Path(".").rglob("*")):
        if path.is_file() and ".git" not in path.parts:
            final[path.as_posix()] = path.read_text()
    return final


def write(files):
    """Make the working tree exactly `files`."""
    for path in read_final():
        if path not in files:
            pathlib.Path(path).unlink()
    for path, text in files.items():
        target = pathlib.Path(path)
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_text(text)


def changelog(final, first, dated=True):
    """The changelog from version `first` down, its top entry dated or not."""
    head, *entries = final.split("\n## ")
    entries = [e for e in entries if not e.startswith("1.4.0")]
    start = next(i for i, e in enumerate(entries) if e.startswith(first))
    entries = entries[start:]
    if not dated:
        _, rest = entries[0].split("\n", 1)
        entries[0] = f"{first} (unreleased)\n{rest}"
    return "\n## ".join([head, *entries])


def versioned(files, final, version):
    for path in ("pyproject.toml", "lanternlog/__init__.py"):
        files[path] = cut(final[path], '"1.4.0"', f'"{version}"')


def main():
    final = read_final()
    known = {
        ".gitignore", "CHANGELOG.md", "README.md", "RELEASING.md", "pyproject.toml",
        "lanternlog/__init__.py", "lanternlog/batch.py", "lanternlog/retry.py",
        "lanternlog/sink.py", "tests/test_batch.py", "tests/test_retry.py",
    }
    missing = known - set(final)
    if missing:
        sys.exit(f"history.py: the project lacks {sorted(missing)}")
    # Anything else the project was given (an instructions file, say) has
    # been there from the first commit.
    extra = {path: text for path, text in final.items() if path not in known}

    # Each file, back through what later commits added.
    sink_8 = final["lanternlog/sink.py"]  # with batches, before the #212 fix
    sink_8 = cut(sink_8, "import Attempts, delay_before", "import delay_before")
    sink_8 = cut(sink_8, "        attempts = Attempts()\n")
    sink_8 = cut(sink_8, "            attempt = attempts.start()\n")
    sink_8 = cut(sink_8, " and attempts.settle(attempt):", ":")
    sink_7 = cut(sink_8, "from lanternlog.batch import Batch\n")
    sink_7 = cut(sink_7, ", batch_size=1")
    sink_7 = cut(sink_7, "        self._batch = Batch(batch_size)\n")
    sink_7 = cut(
        sink_7,
        "        full = self._batch.add(dict(record, service=self.service))\n"
        "        if full:\n"
        "            self._queue.put(full)\n",
        "        self._queue.put([dict(record, service=self.service)])\n",
    )
    sink_7 = cut(
        sink_7,
        '    def flush(self):\n'
        '        """Queue whatever is waiting for a full batch."""\n'
        "        waiting = self._batch.take()\n"
        "        if waiting:\n"
        "            self._queue.put(waiting)\n\n",
    )
    sink_7 = cut(sink_7, "        self.flush()\n")
    sink_5 = cut(  # the thread started on the first send; close() assumed one
        sink_7,
        "        self._worker = threading.Thread(target=self._run, daemon=True)\n"
        "        self._worker.start()\n",
        "        self._worker = None\n",
    )
    sink_5 = cut(
        sink_5,
        '        """Queue one record. Returns at once."""\n',
        '        """Queue one record. Returns at once."""\n'
        "        if self._worker is None:\n"
        "            self._worker = threading.Thread(target=self._run, daemon=True)\n"
        "            self._worker.start()\n",
    )
    sink_3 = cut(sink_5, ", timeout=5.0")
    sink_3 = cut(sink_3, "        self.timeout = timeout\n")
    sink_3 = cut(sink_3, "urlopen(request, timeout=self.timeout)", "urlopen(request)")
    sink_1 = cut(sink_3, "        self.dropped = 0\n")
    sink_1 = cut(
        sink_1,
        "            if not self._deliver(records):\n"
        "                self.dropped += len(records)\n",
        "            self._deliver(records)\n",
    )
    sink_1 = cut(sink_1, "[dict(record, service=self.service)]", "[dict(record)]")

    retry_9 = final["lanternlog/retry.py"]
    retry_8 = retry_9[: retry_9.index("\n\nclass Attempts:")] + "\n"
    retry_3 = cut(retry_8, "MAX_DELAY = 30.0\n")
    retry_3 = cut(retry_3, "min(BASE_DELAY * 2 ** (attempt - 1), MAX_DELAY)",
                  "BASE_DELAY * 2 ** (attempt - 1)")

    tests_9 = final["tests/test_retry.py"]
    tests_8 = cut(tests_9, "import Attempts, delay_before", "import delay_before")
    tests_8 = (
        tests_8[: tests_8.index("class AttemptsTest")]
        + tests_8[tests_8.index('if __name__ == "__main__"'):]
    )
    tests_3 = cut(
        tests_8,
        "\n    def test_delay_is_capped(self):\n"
        "        self.assertEqual(delay_before(12), 30.0)\n",
    )

    readme_8 = cut(
        final["README.md"],
        "| `batch_size` | 1 | Records sent per request; above 1, records wait for a "
        "full batch or for `flush()` |\n",
    )
    readme_7 = readme_8[: readme_8.index("A failed send is retried")] + readme_8[
        readme_8.index("## Versions"):
    ]
    readme_3 = cut(
        readme_7,
        "| `timeout` | 5.0 | Seconds to wait for the collector before a send counts "
        "as failed |\n",
    )

    def tree(version, first, dated, sink, retry, tests, readme, batch=False):
        files = dict(extra)
        for path in (".gitignore", "RELEASING.md"):
            files[path] = final[path]
        versioned(files, final, version)
        files["CHANGELOG.md"] = changelog(final["CHANGELOG.md"], first, dated)
        files["lanternlog/sink.py"] = sink
        files["lanternlog/retry.py"] = retry
        files["tests/test_retry.py"] = tests
        files["README.md"] = readme
        if batch:
            files["lanternlog/batch.py"] = final["lanternlog/batch.py"]
            files["tests/test_batch.py"] = final["tests/test_batch.py"]
        return files

    def commit(files, message, who, when, tag=None):
        write(files)
        git("add", "-A", who=who, when=when)
        git("commit", "-q", "--no-verify", "-m", message, who=who, when=when)
        if tag:
            git("tag", "-a", tag, "-m", f"lanternlog {tag[1:]}", who=who, when=when)

    old = (sink_1, retry_3, tests_3, readme_3)
    commit(tree("1.1.0", "1.1.0", True, *old), "initial import", NOOR,
           "2026-07-01T09:12:00+00:00", tag="v1.1.0")
    old = (sink_3, retry_3, tests_3, readme_3)
    commit(tree("1.1.0", "1.1.0", True, *old),
           "count dropped records; keep service on retried records", TOMAS,
           "2026-07-21T14:40:00+00:00")
    commit(tree("1.2.0", "1.2.0", False, *old), "release 1.2.0", NOOR,
           "2026-07-27T10:05:00+00:00")
    commit(tree("1.2.0", "1.2.0", True, *old), "changelog: 1.2.0 released", NOOR,
           "2026-07-28T08:30:00+00:00", tag="v1.2.0")
    old = (sink_5, retry_8, tests_8, readme_7)
    commit(tree("1.2.0", "1.2.0", True, *old),
           "add a per-send timeout; cap the retry delay", TOMAS,
           "2026-08-20T16:22:00+00:00")
    commit(tree("1.3.0", "1.3.0", False, *old), "release 1.3.0", NOOR,
           "2026-09-14T11:00:00+00:00")
    commit(tree("1.3.0", "1.3.0", True, *old), "changelog: 1.3.0 released", NOOR,
           "2026-09-15T08:45:00+00:00", tag="v1.3.0")
    old = (sink_7, retry_8, tests_8, readme_7)
    commit(tree("1.3.0", "1.3.0", True, *old),
           "fix close() crashing when nothing was sent (#198)", TOMAS,
           "2026-10-02T13:15:00+00:00")
    commit(tree("1.3.1", "1.3.1", False, *old), "release 1.3.1", NOOR,
           "2026-10-05T15:30:00+00:00")
    commit(tree("1.3.1", "1.3.1", True, *old), "changelog: 1.3.1 released", NOOR,
           "2026-10-06T09:02:00+00:00", tag="v1.3.1")
    old = (sink_7, retry_8, tests_8, readme_8)
    commit(tree("1.3.1", "1.3.1", True, *old), "docs: explain the retry delays", TOMAS,
           "2026-10-20T10:48:00+00:00")

    git("checkout", "-q", "-b", "release/1.4.0")
    old = (sink_8, retry_8, tests_8, final["README.md"])
    commit(tree("1.3.1", "1.3.1", True, *old, batch=True), "add batch_size and flush()",
           TOMAS, "2026-11-03T11:20:00+00:00")
    old = (final["lanternlog/sink.py"], retry_9, tests_9, final["README.md"])
    commit(tree("1.3.1", "1.3.1", True, *old, batch=True),
           "fix a record delivered twice when a retry races a timeout (#212)", TOMAS,
           "2026-11-10T17:05:00+00:00")
    commit(final, "release 1.4.0", NOOR, "2026-11-12T10:10:00+00:00")

    if read_final() != final:
        sys.exit("history.py: the last commit is not the project it was given")


if __name__ == "__main__":
    main()
