"""A stand-in for the third-party service the demo shop depends on.

Faults are picked per request so tests and demos can trigger them on
demand: pass an X-Upstream-Fault header, or set UPSTREAM_FAULT for the
whole process.
"""

import os

FAULTS = ("none", "timeout", "error", "rate_limit", "bad_credentials", "dns_failure", "slow")


class UpstreamTimeout(Exception):
    pass


class UpstreamError(Exception):
    pass


class UpstreamBadCredentials(Exception):
    pass


class UpstreamDNSFailure(Exception):
    pass


class UpstreamSlow(Exception):
    pass


class UpstreamRateLimited(Exception):
    def __init__(self, retry_after: int = 30):
        self.retry_after = retry_after


def current_fault(request_fault: str | None) -> str:
    fault = request_fault or os.environ.get("UPSTREAM_FAULT", "none")
    return fault if fault in FAULTS else "none"


def fetch_order_status(order_id: int, fault: str) -> dict:
    if fault == "timeout":
        raise UpstreamTimeout()
    if fault == "error":
        raise UpstreamError()
    if fault == "rate_limit":
        raise UpstreamRateLimited()
    if fault == "bad_credentials":
        raise UpstreamBadCredentials()
    if fault == "dns_failure":
        raise UpstreamDNSFailure()
    if fault == "slow":
        raise UpstreamSlow()
    return {"order_id": order_id, "status": "shipped", "carrier": "demo-post"}
