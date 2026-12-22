"""Says where the service listens. The listener itself isn't written yet."""

from pathlib import Path

from gatehouse.settings import load

settings = load(Path("config.json"))
print(f"{settings.name} ({settings.environment}) on port {settings.port}")
