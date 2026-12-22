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
