# lanternlog

Ships structured log records from a Python service to a collector, in the
background, without blocking the code that logs.

```python
from lanternlog import Sink

sink = Sink("https://collector.example.org/ingest", service="checkout")
sink.send({"event": "order_placed", "order": 1042})
sink.close()
```

## Settings

| Setting | Default | Meaning |
|---|---|---|
| `timeout` | 5.0 | Seconds to wait for the collector before a send counts as failed |
| `retries` | 3 | How many times a failed send is tried again |
| `batch_size` | 1 | Records sent per request; above 1, records wait for a full batch or for `flush()` |

A failed send is retried with a growing delay: 0.5 s, 1 s, 2 s and so on,
capped at 30 s. A record is dropped, and counted in `sink.dropped`, once its
retries are used up.

## Versions

`CHANGELOG.md` lists what each version changed. `RELEASING.md` describes how
a version is released.

## Development

```
python3 -m unittest discover -s tests
```
