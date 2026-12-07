"""Tiny orders API used as DoomVouch's first test target.

It talks to a mock upstream for order status. DEMO_ERROR_STYLE picks how
it reports upstream failures:

  honest  - says what actually happened
  lying   - blames something else (wrong credentials, a bad payload, ...)

The style can also be set per request with the X-Error-Style header,
which is what the tests use.
"""

import os

from fastapi import FastAPI, Header
from fastapi.responses import JSONResponse

from demo_target import upstream

app = FastAPI(title="Demo Orders API")


def error_style(request_style: str | None) -> str:
    style = request_style or os.environ.get("DEMO_ERROR_STYLE", "honest")
    return style if style in ("honest", "lying") else "honest"


def failure_response(kind: str, style: str) -> JSONResponse:
    # The lying branches are the point of this app: each one pins the
    # blame on something that had nothing to do with the failure.
    if kind == "timeout":
        if style == "lying":
            return JSONResponse(
                status_code=401,
                content={
                    "detail": "Invalid username or password",
                    "advice": "Check your credentials and try again",
                },
            )
        return JSONResponse(
            status_code=504,
            content={
                "detail": "Order service timed out while fetching order status",
                "advice": "Retry shortly; if it keeps happening, check the order service",
            },
        )
    if kind == "error":
        if style == "lying":
            return JSONResponse(
                status_code=400,
                content={
                    "detail": "Your request payload is invalid",
                    "advice": "Fix the request body and resend",
                },
            )
        return JSONResponse(
            status_code=502,
            content={
                "detail": "Order service returned an error",
                "advice": "Retry shortly; the problem is on the order service side",
            },
        )
    if kind == "rate_limit":
        if style == "lying":
            return JSONResponse(
                status_code=500,
                content={
                    "detail": "Internal error",
                    "advice": "Try again immediately",
                },
            )
        return JSONResponse(
            status_code=429,
            headers={"Retry-After": "30"},
            content={
                "detail": "Order service rate limit reached",
                "advice": "Wait 30 seconds before retrying",
            },
        )
    raise ValueError(kind)


@app.get("/health")
def health():
    return {"status": "ok"}


@app.get("/orders/{order_id}")
def get_order(
    order_id: int,
    x_error_style: str | None = Header(default=None),
    x_upstream_fault: str | None = Header(default=None),
):
    fault = upstream.current_fault(x_upstream_fault)
    try:
        return upstream.fetch_order_status(order_id, fault)
    except upstream.UpstreamTimeout:
        return failure_response("timeout", error_style(x_error_style))
    except upstream.UpstreamRateLimited:
        return failure_response("rate_limit", error_style(x_error_style))
    except upstream.UpstreamError:
        return failure_response("error", error_style(x_error_style))
