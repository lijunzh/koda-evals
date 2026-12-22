# pumpworks

Reports on the pumping stations of a water utility.

- `pumpworks/sites.py`: the site register, as exported
- `pumpworks/report.py`: totals by area and by age

    python3 -c "from pumpworks.report import capacity; print(capacity('north'))"
