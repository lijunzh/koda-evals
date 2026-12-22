"""The service's settings, from a JSON file."""

import json
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any, Dict, Tuple


@dataclass(frozen=True)
class Settings:
    """What the file may set, and what holds when it doesn't."""

    port: int  # a number, the only setting without a default
    name: str = "gatehouse"
    environment: str = "development"
    log_level: str = "info"
    database: Dict[str, Any] = field(default_factory=dict)
    open_hours: Tuple[str, str] = ("00:00", "24:00")


def load(path: Path) -> Settings:
    values = json.loads(path.read_text(encoding="utf-8"))
    if not isinstance(values.get("port"), int):
        raise ValueError("port must be a number")
    if "open_hours" in values:
        first, last = values["open_hours"]
        values["open_hours"] = (first, last)
    return Settings(**values)
