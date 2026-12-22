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
- Anything about the day itself goes under #exchange, not `#swap-archive`.
