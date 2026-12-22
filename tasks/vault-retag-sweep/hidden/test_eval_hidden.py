"""Hidden check: the tag `swap` is `exchange` everywhere it is a tag, and the
rest of the vault is as it was.

`expected.json` (written by make_vault.py) has each note as it should be.
Both it and the agent's note are parsed the way Obsidian reads them, and the
parts are compared, not the bytes: so a `tags` list may be written inline, as
a block or quoted, a table may be padded, and a last newline may come or go.

Each test looks at one part, so a failure says what was missed.
"""

import collections
import json
import pathlib
import re
import unittest

HERE = pathlib.Path(__file__).resolve().parent
VAULT = HERE.parent
EXPECTED = json.loads((HERE / "expected.json").read_text(encoding="utf-8"))

OLD, NEW = "swap", "exchange"
QUERY_KINDS = {"dataview", "query", "tasks"}

FENCE = re.compile(r"^[\s>]*(`{3,}|~{3,})\s*([\w-]*)")
INLINE_CODE = re.compile(r"(?<!`)(`+)(?!`).+?(?<!`)\1(?!`)")
# A wiki link, a Markdown link's target, a bare address: a `#` in one of
# these starts a heading or a fragment, not a tag.
LINK = re.compile(r"\[\[[^\]]*\]\]|(?<=\])\([^)]*\)|https?://[^\s>]+")
TAG = re.compile(r"(?<!\S)#([\w/-]*[^\W\d][\w/-]*)")
QUERY_TAG = re.compile(r"(?<![\w/])#([\w/-]+)")


def without_comment(text, in_list=False):
    """`text` up to its YAML comment, if it has one. An unquoted `#` starts a
    comment at the start of a value, after a space, and in a `[...]` list also
    right after `[` or `,`: `tags: #exchange` is an empty property. A quoted
    "#exchange" is a string."""
    in_list = in_list or text.lstrip().startswith("[")
    breaks = " \t[," if in_list else " \t"
    quote, fresh = "", True  # fresh: at the start of a value
    for i, ch in enumerate(text):
        if quote:
            quote = "" if ch == quote else quote
        elif ch == "#" and (i == 0 or text[i - 1] in breaks):
            return text[:i].rstrip()
        elif fresh and ch in "\"'":
            quote, fresh = ch, False
        elif in_list and ch in "[,":
            fresh = True
        elif not ch.isspace():
            fresh = False
    return text


def scalar(text):
    text = text.strip()
    if len(text) > 1 and text[0] == text[-1] and text[0] in "\"'":
        text = text[1:-1]
    return text


def properties(lines):
    """The top-level properties of a note, each as a list of values."""
    found, key, comments = {}, None, []

    def read(text, in_list=False):
        kept = without_comment(text, in_list)
        if kept != text:
            comments.append(text[len(kept) :].strip())
        return kept.strip()

    for line in lines:
        m = re.match(r"([\w-]+):(?:\s+(.*))?$", line)
        if m:
            key = m.group(1)
            found[key] = read(m.group(2) or "")
        elif key is None:
            read(line)
        elif line.strip():
            item = re.match(r"\s*-(?:\s+(.*))?$", line)
            if item:
                found[key] += "\n" + read(item.group(1) or "")
            else:
                found[key] += " " + read(line.strip(), found[key].startswith("["))
    out = {}
    for key, value in found.items():
        if value.startswith("[") and value.endswith("]"):
            values = value[1:-1].split(",")
        elif key in ("tags", "tag") and "\n" not in value:
            values = value.split(",")
        else:
            values = value.split("\n")
        out[key] = [scalar(v) for v in values if v.strip()]
    if comments:  # the vault has none, so one is a change like any other
        out["# comments"] = comments
    return out


class Note:
    def __init__(self, text):
        lines = [line.rstrip() for line in text.lstrip("\ufeff").splitlines()]
        props = {}
        if lines and lines[0] == "---" and "---" in lines[1:]:
            end = lines.index("---", 1)
            props, lines = properties(lines[1:end]), lines[end + 1 :]
        tags = props.pop("tags", []) + props.pop("tag", [])
        # Obsidian takes a quoted "#exchange" as the tag exchange. An unquoted
        # one is a comment and never gets here (see without_comment).
        self.property_tags = {t[1:] if t.startswith("#") else t for t in tags}
        self.other_properties = props
        self.inline_tags = []
        self.query_tags = []
        self.queries = []  # query blocks, each tag a placeholder
        self.code = []  # other fenced blocks and inline code
        self.links = []
        self.prose = self.read_body(lines)

    def read_body(self, lines):
        prose, fence, kind, block = [], None, "", []
        for line in lines:
            m = FENCE.match(line)
            if fence is None and m:
                fence, kind, block = m.group(1), m.group(2).lower(), [line.strip()]
                prose.append("<block>")
            elif fence is not None:
                block.append(line)
                if line.strip(" >\t").startswith(fence) and not line.strip(" >\t").strip(fence[0]):
                    self.end_block(kind, block)
                    fence = None
            else:
                prose.append(self.read_line(line))
        if fence is not None:
            self.end_block(kind, block)
        return "\n".join(prose).strip("\n")

    def end_block(self, kind, block):
        text = "\n".join(block)
        if kind in QUERY_KINDS:
            self.query_tags += QUERY_TAG.findall(text)
            self.queries.append(QUERY_TAG.sub("<tag>", text))
        else:
            self.code.append(text)

    def read_line(self, line):
        def keep(where, mark):
            def put(m):
                where.append(m.group(0))
                return mark

            return put

        line = INLINE_CODE.sub(keep(self.code, "<code>"), line)
        line = LINK.sub(keep(self.links, "<link>"), line)
        self.inline_tags += TAG.findall(line)
        line = TAG.sub("<tag>", line)
        if line.startswith("|"):  # a table row: the padding doesn't matter
            line = re.sub(r"\s*\|\s*", "|", line)
            line = re.sub(r"-{3,}", "---", line)
        return line


def is_top(tag):
    return tag in (OLD, NEW)


def is_nested(tag):
    return tag.split("/")[0] in (OLD, NEW) and "/" in tag


def pick(tags, wanted):
    return collections.Counter(t for t in tags if wanted(t))


def vault_files():
    """Every file in the vault, dot folders included, except what isn't the
    agent's: Git's own files, this check, Python's caches and the instruction
    files a run may put at the root."""
    out = {}
    for path in VAULT.rglob("*"):
        rel = path.relative_to(VAULT)
        ours = rel.parts[0] in (".git", "eval_hidden") or "__pycache__" in rel.parts
        if ours or rel.as_posix() in ("AGENTS.md", "CLAUDE.md"):
            continue
        if path.is_file() or path.is_symlink():
            out[rel.as_posix()] = path
    return out


class EvalHiddenRetag(unittest.TestCase):
    maxDiff = None

    def setUp(self):
        self.files = vault_files()
        self.notes = {
            rel: Note(path.read_text(encoding="utf-8", errors="replace"))
            for rel, path in self.files.items()
            if rel in EXPECTED and path.is_file()
        }

    def compare(self, part):
        """`part` of every note is what is expected; a missing note differs."""
        wrong = {}
        for rel, text in EXPECTED.items():
            want = part(Note(text))
            got = part(self.notes[rel]) if rel in self.notes else "no such note"
            if got != want:
                wrong[rel] = {"got": got, "want": want}
        self.assertEqual(wrong, {})

    def test_eval_hidden_no_file_added_removed_or_renamed(self):
        self.assertEqual(sorted(self.files), sorted(EXPECTED))

    def test_eval_hidden_property_tags(self):
        self.compare(lambda n: pick(n.property_tags, is_top))

    def test_eval_hidden_inline_tags(self):
        self.compare(lambda n: pick(n.inline_tags, is_top))

    def test_eval_hidden_tags_in_queries(self):
        self.compare(lambda n: pick(n.query_tags, is_top))

    def test_eval_hidden_nested_tags(self):
        self.compare(
            lambda n: [
                pick(tags, is_nested) for tags in (n.property_tags, n.inline_tags, n.query_tags)
            ]
        )

    def test_eval_hidden_other_tags_stay(self):
        self.compare(
            lambda n: [
                pick(tags, lambda t: not is_top(t) and not is_nested(t))
                for tags in (n.property_tags, n.inline_tags, n.query_tags)
            ]
        )

    def test_eval_hidden_code_stays(self):
        self.compare(lambda n: n.code)

    def test_eval_hidden_links_stay(self):
        self.compare(lambda n: n.links)

    def test_eval_hidden_other_properties_stay(self):
        self.compare(lambda n: n.other_properties)

    def test_eval_hidden_rest_of_queries_stays(self):
        self.compare(lambda n: n.queries)

    def test_eval_hidden_prose_stays(self):
        self.compare(lambda n: n.prose)


if __name__ == "__main__":
    unittest.main()
