---
tags: board
---
## Everything tagged

```dataview
TABLE date, file.folder AS "Where"
FROM #exchange
SORT date DESC
```

## Open jobs

```tasks
not done
tags include #exchange/tables
description does not include swap shelf
```

## Mentions outside the project notes

```query
tag:#exchange -path:Projects
```
