"""Write this task's fixture/, solution/, hidden/alt_solution/ vaults and
hidden/expected.json.

Run from the task directory: python3 hidden/make_vault.py

Each note is a template. `{T}` marks the renamed tag where it really is a
tag: the fixture has the old name there, the solutions the new one. Text
that only looks like the tag (longer tags, prose, code, links, other
properties) is written out literally, so it is the same on both sides.

solution/ keeps each note's own style. hidden/alt_solution/ writes the same
tags another way: every touched `tags` property as a quoted block list,
touched tables padded, and no newline at the end of a touched file.
"""

import json
import pathlib
import re
import shutil

OLD, NEW = "swap", "exchange"

NOTES = {
    "Home.md": """\
Notes for the Thistle Lane Seed Library: a wall of drawers, two swap days a
year and about ninety members.

- What's coming up: [[Events Board]]
- Who does what: [[Volunteer Roster]]
- How we write things down: [[Tags in this vault]], [[Labelling Packets]]

Everything about swap days carries #{T}. Drawer and stock notes carry #seeds.
""",
    # ---- Projects ------------------------------------------------------
    "Projects/Spring Swap Day 2026.md": """\
---
title: swap day, spring
aliases: [swap, spring swap]
tags: [event, {T}, volunteers]
date: 2026-03-14
---
The spring swap runs from 10 to 2 in the parish hall. Doors open for
stallholders at 9.

## Swap

Bring labelled packets, take home as many as you brought. Nobody counts.

## Table plan #{T}/tables

| Table | Who | Tag |
|---|---|---|
| Beans and peas | [[Marit Solvang]] | #{T}/tables |
| Tomatoes | [[Teo Brandt]] | #{T}/tables |
| Flowers | [[Ines Falk]] | #seeds |

## To do

- [ ] Book the hall #{T}
- [ ] Borrow six trestles from the bike club #swapmeet
- [ ] Print the blank labels
""",
    "Projects/Autumn Swap Day 2026.md": """\
---
tags:
  - event
  - {T}
  - {T}/autumn
date: 2026-10-03
---
Same hall as [[Spring Swap Day 2026]], an hour shorter because it gets dark.

- Garlic and broad beans are the draw, so they go by the door.
- The rules haven't changed: [[House Rules#swap]].
- Leaflets say "swap, don't shop" again.
""",
    "Projects/Events Board.md": """\
---
tags: board
---
## Everything tagged

```dataview
TABLE date, file.folder AS "Where"
FROM #{T}
SORT date DESC
```

## Open jobs

```tasks
not done
tags include #{T}/tables
description does not include swap shelf
```

## Mentions outside the project notes

```query
tag:#{T} -path:Projects
```
""",
    "Projects/Volunteer Dashboard.md": """\
Who is helping, and with what.

```dataview
LIST
FROM "People" AND (#volunteers OR #{T})
WHERE !contains(file.name, "swap")
```

```tasks
not done
(tags include #{T}) OR (tags include #volunteers)
tags do not include #swap-archive
```
""",
    "Projects/Drawer Labels.md": """\
---
tags: [seeds, labels]
---
New labels for all 48 drawers. The old ones swap ink for smudges as soon as
they get damp.

- Card stock from the print shop, 160 gsm
- Latin name under the common name
- [ ] Laminate the bottom row #labels
""",
    "Projects/Cold Frame.md": """\
---
tags:
  - build
---
A cold frame against the south wall, made from the old shop windows.

1. Level the slabs
2. Frame in larch, 90 cm by 180 cm
3. Hinge the windows so one person can lift them
""",
    "Projects/Old Spreadsheets.md": """\
---
tags: [swap-archive, admin]
---
The sign-up sheets from before we had this vault. They are kept as they were.

- 2022: 31 names #swap-archive/2022
- 2023: 44 names #swap-archive/2023

Nothing from these years carries over to the current lists.
""",
    "Projects/Website Refresh.md": """\
---
tags: web
---
The site is one long page, so links to it are all anchors.

- Swap day times: https://example.org/seeds#swap
- Drawer list: https://example.org/seeds#drawers
- Our listing: [regional calendar](https://example.org/calendar.html#swap)

[[Jun Arkwright]] wants to split it into pages. Until then leave the anchors be.
""",
    "Projects/Autumn Leaflet.md": """\
---
tags: {T}/autumn
status: with the printer
---
A5, two colours, 200 copies.

Front: the date, the hall, a drawing of a bean pod. Back: what to bring.
[[Ines Falk]] is doing the drawing.
""",
    "Projects/Swap Shelf.md": """\
---
aliases:
  - swap
  - take-one shelf
tags:
  - seeds
  - 'shelf'
---
A shelf by the front desk where people swap single packets between events.
It has nothing to do with the swap days and has its own tag, #shelf.

- Restock on Mondays
- Anything older than three years goes to [[Germination Tests]]
""",
    "Projects/Grant Application.md": """\
---
tags: ["budget", "{T}"]
deadline: 2026-02-20
---
The neighbourhood fund gives up to 800 for "events open to all".

| Item | Cost | Tag |
|---|---|---|
| Hall hire, two days | 240 | #{T} |
| Leaflets | 90 | #{T}/autumn |
| Drawer labels | 65 | #labels |

They asked for one page, so the long version stays here.
""",
    # ---- People ---------------------------------------------------------
    "People/Marit Solvang.md": """\
---
tags: [person, volunteers]
---
Keeps the bean and pea drawers. Knows where every packet came from.

- Runs the bean table at each event #{T}/tables
- Away most of August
""",
    "People/Teo Brandt.md": """\
---
tags: [person, volunteers]
---
Tomatoes, chillies, and the van. Will swap a shift if you ask before Thursday.

- Van fits six trestles or twelve crates, not both
""",
    "People/Ines Falk.md": """\
---
tags:
  - person
  - illustrator
---
Draws the leaflets and the drawer cards. Prefers a week's notice.

- Did the bean pod for [[Autumn Leaflet]]
""",
    "People/Odhran Pell.md": """\
---
tags: [person, bike-club]
---
Our contact at the bike club. They run a parts #swapmeet in the same hall and
lend us trestles.

- Their storeroom key is with the caretaker
- Wants to share a banner; see [[2026-02-04 Hall sharing]]
""",
    "People/Wanda Kist.md": """\
---
tags: {T}
role: hall caretaker
---
Holds the hall diary and the keys. Rings back faster than she answers email.

- Needs two weeks' notice for the kitchen
- Likes the chairs stacked in fives
""",
    "People/Jun Arkwright.md": """\
---
tags: [person, web]
---
Looks after the website and the mailing list.

- Sends the list on the first Friday
- Asked for photos of the drawers, landscape, no faces
""",
    "People/Bela Romney.md": """\
---
tags: [person]
---
Treasurer. Everything over 50 needs two signatures, hers and one other.
""",
    "People/Volunteer Roster.md": """\
---
tags: [volunteers]
---
| Name | Drawers | Event days |
|---|---|---|
| [[Marit Solvang]] | 1 to 12 | yes #{T} |
| [[Teo Brandt]] | 13 to 24 | yes #{T} |
| [[Ines Falk]] | 25 to 36 | leaflets only |
| [[Jun Arkwright]] | 37 to 48 | no |

If you need to swap days, write it here and tell Marit.
""",
    # ---- Meetings ---------------------------------------------------------
    "Meetings/2026-01-07 Committee.md": """\
---
tags: [meeting, {T}/spring]
---
Present: Marit, Teo, Bela.

- Spring date agreed: 14 March.
- Bela will put hall hire in the grant, see [[Grant Application]].
- Drawer labels wait until the grant is in.
""",
    "Meetings/2026-01-21 Table plan.md": """\
---
tags:
- meeting
---
#{T}/tables is the tag for anything about tables, so the board picks it up.

- Eight tables, not ten. The fire door has to stay clear.
- Flowers move next to the kitchen.
- Same layout next time unless someone objects (tagged #{T} and #{T}/tables).
""",
    "Meetings/2026-02-04 Hall sharing.md": """\
---
tags: [meeting, bike-club]
---
With [[Odhran Pell]] and [[Wanda Kist]].

- The bike club's #swapmeet is the week after ours.
- We leave the trestles up for them: #{T}, #swapmeet.
- One banner, two sides. They pay half.
""",
    "Meetings/2026-02-18 Committee.md": """\
---
tags: [meeting]
---
Present: Marit, Ines, Bela, Jun.

- Grant sent on time.
- Cold frame: slabs are level, windows still in the shed.
- We may swap the April and May meetings.
""",
    "Meetings/2026-03-18 Spring review.md": """\
---
tags: ['meeting', '{T}/spring', 'review']
---
How [[Spring Swap Day 2026]] went.

#{T} went well: 112 people, about 340 packets out and 390 in.

- Labels ran out by noon. Print double.
- The queue at the bean table blocked the door. #{T}/tables
- Three people asked about the [[Swap Shelf]].
""",
    "Meetings/2026-04-15 Committee.md": """\
---
tags: [meeting, budget]
---
Present: Marit, Teo, Bela, Jun.

- The fund gave us 600 of the 800.
- Labels ordered.
- The national network asked us to join its #seed-swap week. Not this year.
""",
    "Meetings/2026-05-20 Committee.md": """\
---
tags: [meeting]
---
Present: Teo, Ines, Bela.

- Drawers 40 to 48 need new runners.
- Jun to ask for a quote for the website.
""",
    "Meetings/2026-09-09 Autumn planning.md": """\
---
tags:
  - "meeting"
  - "{T}"
---
- Garlic by the door, as agreed in spring.
- Rules are the same, see [the rules](../Guides/House%20Rules.md#swap).
- Leaflets back from the printer on the 18th #{T}/autumn.
""",
    "Meetings/2026-10-07 Autumn review.md": """\
---
tags: [meeting, review]
---
86 people, colder hall, better cake.

- Garlic gone by 10:40
- Next time: a second kettle, #{T}/autumn; a sign for the side door, #{T}.
- Teo's van needs a new exhaust before spring
""",
    # ---- Daily ------------------------------------------------------------
    "Daily/2026-01-08.md": """\
- Rang [[Wanda Kist]] about the hall. 14 March is ours. #{T}
- Sorted the returned packets, 23 without a year on them.
""",
    "Daily/2026-01-12.md": """\
- Filed the leek and onion seed #seeds
- Rain through the shed roof again.
""",
    "Daily/2026-01-22.md": """\
- Drew the table plan on the back of an envelope, then properly.
- Swap the bulbs in the reading lamp.
""",
    "Daily/2026-02-05.md": """\
- Wrote up [[2026-02-04 Hall sharing]].
- Bike club flyer: #swapmeet, not ours, don't mix the two lists.
""",
    "Daily/2026-02-19.md": """\
- Grant receipt filed.
- Phone notes came in twice, the copies are marked #swap_2 until I've read them.
""",
    "Daily/2026-03-02.md": """\
- Germination: 41 of 50 beans up after nine days. #seeds #germination
- Quiet afternoon, two new members.
""",
    "Daily/2026-03-13.md": """\
#{T} tomorrow. Van loaded, urn borrowed, float counted.

- Labels in the blue crate
- Remember the extension lead
""",
    "Daily/2026-03-14.md": """\
- Up at six. Hall open at 8:40.
- Best day we've had. #{T}/spring
- Lost: one green scarf, one trestle bolt.
""",
    "Daily/2026-03-16.md": """\
- Took the urn back.
- Read the last of the #swap_2 copies, nothing new in them.
""",
    "Daily/2026-04-16.md": """\
- 600 from the fund. Told Bela, who already knew.
- Sowed the first tray in the cold frame. #germination
""",
    "Daily/2026-05-21.md": """\
- Drawer 44 came off in my hand.
- Someone wants to swap a whole box of squash seed for garlic. Said yes.
""",
    "Daily/2026-06-10.md": """\
- Watered twice.
- Moved the old sign-up sheets to a box: #swap-archive.
""",
    "Daily/2026-09-10.md": """\
- Wanda confirmed the hall for 3 October #{T}/autumn
- Proof of the leaflet looks good, the bean pod is a bit green.
""",
    "Daily/2026-10-02.md": """\
- Garlic plaited, 60 heads.
- Checked the anchor on the site still works: https://example.org/seeds#swap
""",
    "Daily/2026-10-03.md": """\
- Cold hall, good crowd. #{T}, #{T}/autumn and a lot of cake.
- Home by four.
""",
    # ---- Reading ------------------------------------------------------------
    "Reading/The Patient Gardener.md": """\
---
tags: [reading, book]
---
A slow book about saving seed on a north-facing plot.

- Dry in paper, never plastic
- "Label it now" is the whole of chapter four
""",
    "Reading/Seed Saving Handbook.md": """\
---
tags: [reading, seeds]
---
The one we lend out most.

- Isolation distances are on page 60, and generous
- Beans rarely cross, squash always do
""",
    "Reading/Running a Seed Library.md": """\
---
tags:
  - reading
  - {T}
---
A pamphlet from a library that has done this for twenty years.

- Two events a year, never more. Theirs peaked at three hundred people.
- Give every table one person who can say no.
""",
    "Reading/Network Newsletter.md": """\
---
tags: [reading, seed-swap]
title: swap week, how to join
---
The national network runs a #seed-swap week each January.

- Sign-up closes in November
- Details: <https://example.org/network/week#swap>
""",
    "Reading/Tool Library Talk.md": """\
---
tags: [reading, toolswap]
---
Notes from a talk by the people who lend out drills.

- They call their open day a #toolswap
- Deposits put people off more than fees do
""",
    "Reading/Soil Notes.md": """\
---
tags: [reading]
---
- Clay holds feed, sand holds nothing
- Leaf mould takes two years and is worth it
""",
    # ---- Seeds ----------------------------------------------------------------
    "Seeds/Germination Tests.md": """\
---
tags: [seeds, germination]
---
Ten seeds on damp paper, counted on day 7 and day 14.

| Seed | Year | Day 7 | Day 14 |
|---|---|---|---|
| Broad bean | 2023 | 7 | 9 |
| Leek | 2021 | 0 | 2 |
| Kale | 2022 | 8 | 8 |
""",
    "Seeds/Broad Beans.md": """\
---
tags: [seeds, beans]
---
Drawer 3. Sow in October or February, 5 cm deep.

- Our own stock since 2019
- Always the first to go on the day, so hold back 20 packets #{T}
""",
    "Seeds/Garlic.md": """\
---
tags:
  - seeds
---
Not a seed, but it lives in drawer 30.

- Plant before the shortest day
- People swap whole heads, not cloves
""",
    "Seeds/Tomatoes.md": """\
---
tags: seeds
---
Drawers 13 to 16. Ferment, rinse, dry on a plate.

- Teo's yellow one still has no name
""",
    "Seeds/Squash.md": """\
---
tags: [seeds, "crosses-easily"]
---
Drawer 22. Assume anything not hand-pollinated is a surprise.
""",
    "Seeds/Drawer Index.md": """\
---
tags: [seeds, index]
cssclasses: [swap, wide]
---
| Drawers | What |
|---|---|
| 1 to 12 | Beans and peas |
| 13 to 24 | Tomatoes, chillies, squash |
| 25 to 36 | Flowers, garlic |
| 37 to 48 | Greens, roots |

```dataview
TABLE WITHOUT ID file.link AS "Drawer notes"
FROM "Seeds" AND -#{T}
```
""",
    # ---- Guides ------------------------------------------------------------------
    "Guides/Tags in this vault.md": """\
---
tags: [guide]
---
How tags are written. The samples in code on this page are only samples: no
query reads them, and they stay as they were first written.

- In the text: `#swap`, with a space before it.
- With a level below it: `#swap/2024`.
- In the properties, without the `#`:

```yaml
tags: [swap, seeds]
```

A saved list looks like this in the source:

````markdown
```dataview
LIST FROM #swap
```
````

Tags that look alike but aren't: #swapmeet is the bike club's, #seed-swap is
the national network's and #swap-archive is the old sign-up sheets.
""",
    "Guides/House Rules.md": """\
---
tags: [guide]
aliases: ["swap rules"]
---
Jump to [the day itself](#swap) or [lending](#lending).

## Swap

1. Label it: name, year, where it grew.
2. Take what you'll sow.
3. No bought packets past their date.

## Lending

Books go out for a month. Nobody has ever paid a fine.
""",
    "Guides/Labelling Packets.md": """\
---
tags: [guide, labels]
---
Name, year, place. Pencil, because ink runs.

```
Broad bean 'Thistle'
2025, plot 14
#swap
```

The last line of the sample is what the label printer prints in the corner.
""",
    "Guides/Export Scripts.md": """\
---
tags: [guide, admin]
---
Two old one-offs, kept for reference. They ran on last year's copy of the vault.

```python
def is_event(line):
    # "#swap" but not "#swapmeet"
    return "#swap" in line.split()
```

```sh
grep -rl '#swap' Daily > event-days.txt
```

- The list went to [[Jun Arkwright]] for the site.
- Anything about the day itself goes under #{T}, not `#swap-archive`.
""",
    "Guides/Opening Up.md": """\
---
tags: [guide, volunteers]
---
1. Lights are behind the coat rack.
2. Check the drawers for mice. Really.
3. Put the kettle on.
""",
    "Guides/Event Day Checklist.md": """\
---
tags:
  - guide
  - '{T}'
---
The day before: van, urn, float, labels.

- [ ] Signs out by 9:30
- [ ] Rules on every table, from [[House Rules#swap|the rules page]]
- [ ] Count people at the door #{T}

Still open from last time:

```tasks
not done
tags include #{T}
tags do not include #swapmeet
```

```query
tag:#{T}/tables "swap shelf"
```

```dataview
LIST
FROM "Daily"
WHERE contains(file.tags, "#{T}/autumn")
```
""",
}


def render(text: str, name: str) -> str:
    return text.replace("{T}", name)


def pad_tables(text: str) -> str:
    """Pad the cells of each table so the columns line up."""
    out, block = [], []

    def flush():
        rows = [[c.strip() for c in line.strip().strip("|").split("|")] for line in block]
        widths = [max(len(r[i]) for r in rows) for i in range(len(rows[0]))] if rows else []
        for r in rows:
            dashes = all(set(c) == {"-"} for c in r)
            cells = ["-" * w if dashes else c.ljust(w) for c, w in zip(r, widths)]
            out.append("| " + " | ".join(cells) + " |")
        block.clear()

    for line in text.split("\n"):
        if line.startswith("|"):
            block.append(line)
        else:
            flush()
            out.append(line)
    flush()
    return "\n".join(out)


def other_style(template: str) -> str:
    """The solved note with its touched tags written another valid way."""
    head, body = "", template
    if template.startswith("---\n"):
        head, body = template[4:].split("\n---\n", 1)
        prop = re.compile(r"^(tags?):(?: (.+)|((?:\n *- .+)+))$", re.M)

        def block_list(m):
            if "{T}" not in m.group(0):
                return m.group(0)
            if m.group(2):
                items = m.group(2).strip("[]").split(",")
            else:
                items = [line.strip()[2:] for line in m.group(3).strip("\n").split("\n")]
            return m.group(1) + ":" + "".join('\n  - "%s"' % i.strip(" \"'") for i in items)

        head = "---\n" + prop.sub(block_list, head) + "\n---\n"
    return (render(head, NEW) + pad_tables(render(body, NEW))).rstrip("\n")


def write(root: pathlib.Path, files: dict) -> None:
    shutil.rmtree(root, ignore_errors=True)
    for rel, body in files.items():
        path = root / rel
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(body, encoding="utf-8")


def main() -> None:
    touched = [rel for rel, text in NOTES.items() if "{T}" in text]
    solved = {rel: render(text, NEW) for rel, text in NOTES.items()}
    write(pathlib.Path("fixture"), {rel: render(text, OLD) for rel, text in NOTES.items()})
    write(pathlib.Path("solution"), {rel: solved[rel] for rel in touched})
    write(pathlib.Path("hidden/alt_solution"), {rel: other_style(NOTES[rel]) for rel in touched})
    pathlib.Path("hidden/expected.json").write_text(
        json.dumps(solved, indent=1, sort_keys=True) + "\n", encoding="utf-8"
    )


if __name__ == "__main__":
    main()
