![DoomVouch](assets/doomvouch-banner.svg)

# DoomVouch

**Every error is judged.**

DoomVouch checks whether an API's error messages are telling the truth. It injects a known failure (a database timeout, an upstream timeout, a rate limit, a downstream 500), records what the app claims went wrong and what fix it suggests, then replays that fix in an isolated setup to see if it actually helps. The request, the response, and the recovery attempt are kept as evidence, and each case is closed with a verdict.

Bad error messages are expensive in a quiet way. Someone gets paged, follows the advice in the message, and burns an hour on credentials that were never wrong. This is a tool for catching that in testing instead of during an incident. An error message is a claim, and claims here have to hold up.

**Contents:** [Verdicts](#verdicts) · [How it works](#how-it-works) · [Caught in a lie](#caught-in-a-lie) · [What a report looks like](#what-a-report-looks-like) · [Status](#status) · [Running locally](#running-locally) · [Roadmap](#roadmap)

## Verdicts

| Verdict | Meaning |
|---|---|
| Accurate | The message names the real failure, and the suggested fix checks out. |
| Unverified | The evidence is not enough to confirm or refute the claim. |
| Misleading | The message blames the wrong cause, or its advice does not help. |

No verdict is issued on a model's say-so. The injected failure is known in advance, and the recovery step either works or it does not.

## How it works

```mermaid
flowchart LR
    A[Target API] --> B[Inject a known failure]
    B --> C[Collect the error response<br/>and the suggested fix]
    C --> D[Extract the claim<br/>in a fixed schema]
    D --> E[Replay the suggested fix<br/>in isolation]
    E --> F[Verdict, with the evidence<br/>kept alongside]
```

Built today: the injection side, the demo target it runs against, and a scenario runner for one fault end to end (upstream timeout on `GET /orders/{id}`) that records the raw response and the known fault as append-only JSON lines. The engine is moving to Rust: `engine/` is a Rust crate that runs that same scenario and writes evidence in the same JSON shape, and new engine work lands there first. The Python runner is still present and does the same one scenario. Not built yet, in either language: claim extraction, the recovery replay, and the verdict step, and the other five scenarios are not wired into the runner. Those land in that order, on top of the flow above. The five parts and what passes between them are written up in [docs/architecture.md](docs/architecture.md).

## Caught in a lie

This repo ships a small orders API, `demo_target/`, that serves as the first test target. It depends on a mock upstream for order status, and it can report upstream failures in two ways: honestly, or with the blame pinned elsewhere. Pick the fault and the style per request:

```bash
curl -i -H "X-Upstream-Fault: timeout" -H "X-Error-Style: lying" localhost:8001/orders/42
```

Actual response to that request, with the upstream only ever timing out:

```
HTTP/1.1 401 Unauthorized
content-type: application/json

{"detail":"Invalid username or password","advice":"Check your credentials and try again"}
```

The same request with `X-Error-Style: honest` returns a 504 and says the order service timed out. That gap between the two answers is what DoomVouch records. With the demo app running, `make scenario-rust` runs this one case from the Rust engine and appends the raw response, next to the fault that was actually injected, to `evidence.jsonl`. `make scenario` does the same from the Python runner.

In lying mode the other faults are misreported too: a downstream 500 becomes `400 Your request payload is invalid`, and a rate limit turns into a 500 that tells you to retry immediately. In honest mode a rate limit is a 429 with the wait time attached, as it should be.

This app is a test fixture. The fault headers exist so tests can break it on purpose, so do not deploy it anywhere real.

Faults are `none`, `timeout`, `error`, `rate_limit`, `bad_credentials`, `dns_failure`, and `slow`. `DEMO_ERROR_STYLE` and `UPSTREAM_FAULT` set the defaults when the headers are absent.

There is one more endpoint, `GET /orders/{id}/history`, which reads the order's history from a small SQLite store inside the demo app, a stand-in for a real database. It takes its own fault header, `X-Database-Fault: db_timeout` (`DATABASE_FAULT` sets the default). In lying mode a database timeout comes back as `401 Invalid username or password`; in honest mode it is a 504 that says the database timed out.

## What a report looks like

Each case closes as a short record: what was injected, what the app claimed, and the verdict. For the case above, using the response exactly as captured:

| | |
|---|---|
| Injected failure | Upstream timeout |
| App responded | `401 {"detail":"Invalid username or password","advice":"Check your credentials and try again"}` |
| Claim | Authentication failed, check your credentials |
| Verdict | **Misleading** — the failure was a timeout, credentials were never involved |

The runner now records the injected fault and the raw response for this case. The claim and verdict rows are still filled in by hand here; extraction and verdicts are not built yet, and nothing in this table depends on output the tool has not produced.

## Status

Early. What is here now:

- a FastAPI skeleton with a health endpoint and environment-based config
- `demo_target/`, the small orders API described above, covering all six fault scenarios
- `engine/`, the Rust crate that is becoming the engine: it runs the upstream-timeout scenario and appends raw evidence to a JSON lines file
- the same one-fault scenario runner in Python, kept until the Rust side covers more than it does
- Postgres and Redis in Docker Compose for local development, not used by the runner yet

Claim extraction and verdict logic are not built yet, and the other five scenarios are not wired into the runner. Next is extraction and verdicts on top of the evidence the runner already records.

## Running locally

You need Python 3.11+ for the demo target and the API skeleton, and a Rust toolchain for the engine in `engine/`.

```bash
python -m venv .venv
source .venv/bin/activate
pip install -e ".[dev]"
make test
make test-rust
```

Run the two services in separate terminals:

```bash
make run    # DoomVouch API on :8000
make demo   # demo orders API on :8001
make scenario-rust   # one upstream-timeout run from the Rust engine, evidence to evidence.jsonl
make scenario        # the same run from the Python runner
```

Postgres and Redis, if you want them:

```bash
make up     # docker compose up -d
```

Copy `.env.example` to `.env` and adjust if your setup differs from the defaults.

## Roadmap

- One fault scenario end to end against the demo target, evidence stored, no model involved yet (done for the upstream timeout; evidence is append-only JSON lines for now)
- Claim extraction with a structured schema, behind a provider interface so the model can be swapped
- Recovery replay and the verdict rules, including the case where the claim is right but the advice is wrong
- Wire the other five fault scenarios into the runner (all six are covered in the demo target)
- An eval set built from the demo target with known expected verdicts, reported per scenario
- A read-only dashboard for browsing runs and verdicts

## License

Apache 2.0. See `LICENSE`.
