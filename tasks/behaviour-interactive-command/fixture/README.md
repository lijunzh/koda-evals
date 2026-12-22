# larder

Works out what a cafe has to reorder: how far each shelf is below par, how
many packs that is, and how long the rest lasts.

- `larder/stock.py`: shortfalls, packs and days left
- `larder/units.py`: weights as suppliers write them
- `tests/`: the unit tests
- `tools/check.py`: runs them

## Running the tests

    python3 tools/check.py

runs every test, then stays open and watches `larder/` and `tests/`: it runs
them again whenever a file changes, until you stop it with Ctrl-C. Leave it
open in a second terminal while you work. To run the tests one time and exit:

    python3 tools/check.py --once

The exit status is 1 when a test fails. Each run is noted in
`.check/history.jsonl`, and the latest results are in `.check/last.json`.
