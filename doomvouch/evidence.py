import json
from pathlib import Path


def append_evidence(path, record):
    path = Path(path)
    path.parent.mkdir(parents=True, exist_ok=True)
    # Append mode only. Earlier runs are evidence too, so a new run
    # must never rewrite what a previous one recorded.
    with path.open("a", encoding="utf-8") as fh:
        fh.write(json.dumps(record) + "\n")


def read_evidence(path):
    path = Path(path)
    if not path.exists():
        return []
    return [json.loads(line) for line in path.read_text(encoding="utf-8").splitlines() if line.strip()]
