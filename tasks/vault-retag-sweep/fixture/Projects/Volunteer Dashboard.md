Who is helping, and with what.

```dataview
LIST
FROM "People" AND (#volunteers OR #swap)
WHERE !contains(file.name, "swap")
```

```tasks
not done
(tags include #swap) OR (tags include #volunteers)
tags do not include #swap-archive
```
