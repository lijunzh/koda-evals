"""Grouping records into one request."""


class Batch:
    """Collects records until there are `size` of them."""

    def __init__(self, size):
        if size < 1:
            raise ValueError("batch_size must be at least 1")
        self.size = size
        self.records = []

    def add(self, record):
        """Add a record. Returns the full batch once it is full, else None."""
        self.records.append(record)
        if len(self.records) >= self.size:
            return self.take()
        return None

    def take(self):
        """Everything collected so far, leaving the batch empty."""
        records, self.records = self.records, []
        return records
