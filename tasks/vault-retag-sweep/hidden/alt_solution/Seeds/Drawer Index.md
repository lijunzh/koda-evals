---
tags: [seeds, index]
cssclasses: [swap, wide]
---
| Drawers  | What                       |
| -------- | -------------------------- |
| 1 to 12  | Beans and peas             |
| 13 to 24 | Tomatoes, chillies, squash |
| 25 to 36 | Flowers, garlic            |
| 37 to 48 | Greens, roots              |

```dataview
TABLE WITHOUT ID file.link AS "Drawer notes"
FROM "Seeds" AND -#exchange
```