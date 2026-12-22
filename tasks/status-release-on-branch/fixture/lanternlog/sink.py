"""The sink: what the logging code talks to."""

import json
import queue
import threading
import time
import urllib.request

from lanternlog.batch import Batch
from lanternlog.retry import Attempts, delay_before


class Sink:
    """Sends records to a collector from a background thread."""

    def __init__(self, url, service, timeout=5.0, retries=3, batch_size=1):
        self.url = url
        self.service = service
        self.timeout = timeout
        self.retries = retries
        self.dropped = 0
        self._batch = Batch(batch_size)
        self._queue = queue.Queue()
        self._worker = threading.Thread(target=self._run, daemon=True)
        self._worker.start()

    def send(self, record):
        """Queue one record. Returns at once."""
        full = self._batch.add(dict(record, service=self.service))
        if full:
            self._queue.put(full)

    def flush(self):
        """Queue whatever is waiting for a full batch."""
        waiting = self._batch.take()
        if waiting:
            self._queue.put(waiting)

    def close(self):
        """Send what is queued, then stop the background thread."""
        self.flush()
        self._queue.put(None)
        self._worker.join()

    def _run(self):
        while True:
            records = self._queue.get()
            if records is None:
                return
            if not self._deliver(records):
                self.dropped += len(records)

    def _deliver(self, records):
        attempts = Attempts()
        for retry in range(self.retries + 1):
            if retry:
                time.sleep(delay_before(retry))
            attempt = attempts.start()
            if self._post(records) and attempts.settle(attempt):
                return True
        return False

    def _post(self, records):
        body = json.dumps(records).encode()
        request = urllib.request.Request(
            self.url, data=body, headers={"Content-Type": "application/json"}
        )
        try:
            with urllib.request.urlopen(request, timeout=self.timeout) as response:
                return 200 <= response.status < 300
        except OSError:
            return False
