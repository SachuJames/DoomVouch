import pytest
from fastapi.testclient import TestClient

from demo_target.main import app

client = TestClient(app)


def get_order(style, fault):
    return client.get(
        "/orders/42",
        headers={"X-Error-Style": style, "X-Upstream-Fault": fault},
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


@pytest.mark.parametrize("style", ["honest", "lying"])
def test_style_only_changes_the_message_not_success(style):
    assert get_order(style, "none").status_code == 200
