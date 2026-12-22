Who is helping, and with what.

```dataview
LIST
FROM "People" AND (#volunteers OR #exchange)
WHERE !contains(file.name, "swap")
```

```tasks
not done
(tags include #exchange) OR (tags include #volunteers)
tags do not include #swap-archive
```
