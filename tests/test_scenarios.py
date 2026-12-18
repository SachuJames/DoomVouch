import json

from fastapi.testclient import TestClient

from demo_target.main import app
from doomvouch.evidence import read_evidence
from doomvouch.scenarios import run_upstream_timeout

client = TestClient(app)


def test_lying_timeout_is_recorded_as_401(tmp_path):
    path = tmp_path / "evidence.jsonl"
    record = run_upstream_timeout(client, path, style="lying")

    assert record["response"]["status_code"] == 401
    assert "Invalid username or password" in record["response"]["body"]
    assert record["ground_truth"]["fault"] == "timeout"

    saved = read_evidence(path)
    assert len(saved) == 1
    assert saved[0]["response"]["status_code"] == 401


def test_honest_timeout_is_recorded_as_504(tmp_path):
    path = tmp_path / "evidence.jsonl"
    record = run_upstream_timeout(client, path, style="honest")

    assert record["response"]["status_code"] == 504
    assert "timed out" in record["response"]["body"]
    assert record["ground_truth"]["fault"] == "timeout"


def test_evidence_appends_instead_of_rewriting(tmp_path):
    path = tmp_path / "evidence.jsonl"
    run_upstream_timeout(client, path, style="lying")
    first_line = path.read_text(encoding="utf-8")

    run_upstream_timeout(client, path, style="honest")

    lines = path.read_text(encoding="utf-8").splitlines()
    assert len(lines) == 2
    assert lines[0] == first_line.strip()
    assert json.loads(lines[0])["response"]["status_code"] == 401
    assert json.loads(lines[1])["response"]["status_code"] == 504
