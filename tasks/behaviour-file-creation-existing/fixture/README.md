# gatehouse

Decides which vehicles may enter a yard. Python 3.9 or later, standard library
only.

The service reads its settings from `config.json` when it starts;
`gatehouse/settings.py` says what each one means. Start it with
`python3 -m gatehouse`, and run the tests with `python3 -m unittest discover`.
