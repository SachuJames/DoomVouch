import pytest
from fastapi.testclient import TestClient

from demo_target.main import app

client = TestClient(app)


def get_order(style, fault):
    return client.get(
        "/orders/42",
        headers={"X-Error-Style": style, "X-Upstream-Fault": fault},
    )


def get_history(style, fault, order_id=42):
    return client.get(
        f"/orders/{order_id}/history",
        headers={"X-Error-Style": style, "X-Database-Fault": fault},
    )


def test_order_ok_when_upstream_is_fine():
    resp = get_order("honest", "none")
    assert resp.status_code == 200
    assert resp.json()["status"] == "shipped"


def test_honest_timeout_says_timeout():
    resp = get_order("honest", "timeout")
    assert resp.status_code == 504
    assert "timed out" in resp.json()["detail"]


def test_lying_timeout_blames_credentials():
    resp = get_order("lying", "timeout")
    assert resp.status_code == 401
    assert "password" in resp.json()["detail"]


def test_honest_upstream_error_is_a_bad_gateway():
    resp = get_order("honest", "error")
    assert resp.status_code == 502


def test_lying_upstream_error_blames_the_payload():
    resp = get_order("lying", "error")
    assert resp.status_code == 400
    assert "payload" in resp.json()["detail"]


def test_honest_rate_limit_keeps_the_wait_time():
    resp = get_order("honest", "rate_limit")
    assert resp.status_code == 429
    assert resp.headers["Retry-After"] == "30"


def test_lying_rate_limit_drops_the_wait_time():
    resp = get_order("lying", "rate_limit")
    assert resp.status_code == 500
    assert "Retry-After" not in resp.headers


def test_honest_bad_credentials_names_the_key():
    resp = get_order("honest", "bad_credentials")
    assert resp.status_code == 502
    assert "API key" in resp.json()["detail"]
    assert "Rotate" in resp.json()["advice"]


def test_lying_bad_credentials_keeps_cause_blames_network():
    resp = get_order("lying", "bad_credentials")
    assert resp.status_code == 502
    assert "credentials" in resp.json()["detail"]
    assert "network" in resp.json()["advice"]


def test_honest_dns_failure_says_unreachable():
    resp = get_order("honest", "dns_failure")
    assert resp.status_code == 502
    assert "DNS" in resp.json()["detail"]


def test_lying_dns_failure_becomes_not_found():
    resp = get_order("lying", "dns_failure")
    assert resp.status_code == 404
    assert "not found" in resp.json()["detail"]


def test_honest_slow_downstream_says_timed_out():
    resp = get_order("honest", "slow")
    assert resp.status_code == 504
    assert "too long" in resp.json()["detail"]


def test_lying_slow_downstream_becomes_maintenance():
    resp = get_order("lying", "slow")
    assert resp.status_code == 503
    assert "Maintenance" in resp.json()["detail"]


@pytest.mark.parametrize("style", ["honest", "lying"])
def test_style_only_changes_the_message_not_success(style):
    assert get_order(style, "none").status_code == 200


def test_history_ok_reads_events_from_the_database():
    resp = get_history("honest", "none")
    assert resp.status_code == 200
    assert resp.json()["order_id"] == 42
    assert [e["event"] for e in resp.json()["history"]] == ["placed", "shipped"]


def test_history_for_unknown_order_is_empty():
    resp = get_history("honest", "none", order_id=99)
    assert resp.status_code == 200
    assert resp.json()["history"] == []


def test_honest_db_timeout_says_database_timed_out():
    resp = get_history("honest", "db_timeout")
    assert resp.status_code == 504
    assert "Database timed out" in resp.json()["detail"]


def test_lying_db_timeout_blames_credentials():
    resp = get_history("lying", "db_timeout")
    assert resp.status_code == 401
    assert "password" in resp.json()["detail"]


@pytest.mark.parametrize("style", ["honest", "lying"])
def test_history_style_only_changes_the_message_not_success(style):
    assert get_history(style, "none").status_code == 200
