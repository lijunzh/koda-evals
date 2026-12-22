---
tags:
  - "guide"
  - "exchange"
---
The day before: van, urn, float, labels.

- [ ] Signs out by 9:30
- [ ] Rules on every table, from [[House Rules#swap|the rules page]]
- [ ] Count people at the door #exchange

Still open from last time:

```tasks
not done
tags include #exchange
tags do not include #swapmeet
```

```query
tag:#exchange/tables "swap shelf"
```

```dataview
LIST
FROM "Daily"
WHERE contains(file.tags, "#exchange/autumn")
```