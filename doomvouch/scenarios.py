"""Scenario runner.

One scenario so far: an upstream timeout on GET /orders/{id} against
the demo target. The runner asks the target to fail in a known way,
then records the raw response next to that known fault. Nothing here
interprets the response yet, that comes later.
"""

import argparse
from datetime import datetime, timezone

import httpx

from doomvouch.evidence import append_evidence


def run_upstream_timeout(client, evidence_path, style="lying", order_id=42):
    path = f"/orders/{order_id}"
    headers = {"X-Upstream-Fault": "timeout", "X-Error-Style": style}
    response = client.get(path, headers=headers)

    record = {
        "scenario": "upstream_timeout",
        "recorded_at": datetime.now(timezone.utc).isoformat(),
        "ground_truth": {
            "fault": "timeout",
            "description": "The upstream order service timed out",
        },
        "request": {"method": "GET", "path": path, "headers": headers},
        "response": {"status_code": response.status_code, "body": response.text},
    }
    append_evidence(evidence_path, record)
    return record


def main():
    parser = argparse.ArgumentParser(description="Run one DoomVouch scenario")
    parser.add_argument("--base-url", default="http://localhost:8001")
    parser.add_argument("--style", choices=["honest", "lying"], default="lying")
    parser.add_argument("--order-id", type=int, default=42)
    parser.add_argument("--evidence", default="evidence.jsonl")
    args = parser.parse_args()

    # Targets are local test setups, proxy env vars should not reroute them.
    with httpx.Client(base_url=args.base_url, timeout=10, trust_env=False) as client:
        record = run_upstream_timeout(
            client, args.evidence, style=args.style, order_id=args.order_id
        )
    print(
        f"upstream_timeout ({args.style}): "
        f"target answered {record['response']['status_code']}, "
        f"evidence appended to {args.evidence}"
    )


if __name__ == "__main__":
    main()
