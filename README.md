# DoomVouch

DoomVouch checks whether an API's error messages are telling the truth. It injects a known failure (an upstream timeout, a rate limit, a downstream 500), records what the app claims went wrong and what fix it suggests, then replays that fix in an isolated setup to see if it actually helps. Each case gets a verdict: Accurate, Unverified, or Misleading, with the request, the response, and the recovery attempt kept as evidence.

Bad error messages are expensive in a quiet way. Someone gets paged, follows the advice in the message, and burns an hour on credentials that were never wrong. This is a tool for catching that in testing instead of during an incident.

## Status

Early. What is here now:

- a FastAPI skeleton with a health endpoint and environment-based config
- `demo_target/`, a small orders API that serves as the first test target
- Postgres and Redis in Docker Compose for local development

The scenario engine, claim extraction, and verdict logic are not built yet. They are the next pieces, in that order roughly: get one fault running end to end against the demo target, then add extraction and verdicts on top of plumbing that already works.

## The demo target

Most people do not have a broken API lying around to test against, so this repo ships one. It is a tiny orders API that depends on a mock upstream for order status, and it has two ways of reporting upstream failures:

- `honest` says what happened: a timeout is a 504, a rate limit is a 429 with the wait time attached.
- `lying` pins the blame elsewhere: a timeout comes back as `401 Invalid username or password`, a downstream 500 becomes `400 Your request payload is invalid`, and a rate limit turns into a 500 that tells you to retry immediately.

The fault and the style are picked per request, which keeps the demo easy to poke at:

```bash
curl -i -H "X-Upstream-Fault: timeout" -H "X-Error-Style: lying" localhost:8001/orders/42
```

Actual response to that request, with the upstream only ever timing out:

```
HTTP/1.1 401 Unauthorized
content-type: application/json

{"detail":"Invalid username or password","advice":"Check your credentials and try again"}
```

The same request with `X-Error-Style: honest` returns a 504 and says the order service timed out. That gap between the two answers is exactly what DoomVouch will check once the scenario engine exists.

This app is a test fixture. The fault headers exist so tests can break it on purpose, so do not deploy it anywhere real.

Faults are `none`, `timeout`, `error`, and `rate_limit`. `DEMO_ERROR_STYLE` and `UPSTREAM_FAULT` set the defaults when the headers are absent.

## Running locally

You need Python 3.11+.

```bash
python -m venv .venv
source .venv/bin/activate
pip install -e ".[dev]"
make test
```

Run the two services in separate terminals:

```bash
make run    # DoomVouch API on :8000
make demo   # demo orders API on :8001
```

Postgres and Redis, if you want them:

```bash
make up     # docker compose up -d
```

Copy `.env.example` to `.env` and adjust if your setup differs from the defaults.

## Roadmap

- One fault scenario end to end against the demo target, evidence stored, no model involved yet
- Claim extraction with a structured schema, behind a provider interface so the model can be swapped
- Recovery replay and the verdict rules, including the case where the claim is right but the advice is wrong
- The remaining fault scenarios: database timeout, unreachable downstream, slow downstream
- An eval set built from the demo target with known expected verdicts, reported per scenario
- A read-only dashboard for browsing runs and verdicts

## License

Apache 2.0. See `LICENSE`.
