![DoomVouch](assets/doomvouch-banner.svg)

# DoomVouch

[![CI](https://github.com/SachuJames/DoomVouch/actions/workflows/ci.yml/badge.svg)](https://github.com/SachuJames/DoomVouch/actions/workflows/ci.yml)

**Every error is judged.**

DoomVouch checks whether an API's error messages are telling the truth. It injects a known failure (a database timeout, an upstream timeout, a rate limit, a downstream 500), records what the app claims went wrong and what fix it suggests, then replays that fix in an isolated setup to see if it actually helps. The request, the response, and the recovery attempt are kept as evidence, and each case is closed with a verdict.

Bad error messages are expensive in a quiet way. Someone gets paged, follows the advice in the message, and burns an hour on credentials that were never wrong. This is a tool for catching that in testing instead of during an incident. An error message is a claim, and claims here have to hold up.

**Contents:** [Verdicts](#verdicts) · [How it works](#how-it-works) · [Caught in a lie](#caught-in-a-lie) · [What a report looks like](#what-a-report-looks-like) · [Status](#status) · [Running locally](#running-locally) · [Results so far](#results-so-far) · [Roadmap](#roadmap)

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

Built today: the injection side, the demo target it runs against, and a Rust scenario runner that drives all six upstream faults on `GET /orders/{id}` and the database timeout on `GET /orders/{id}/history` and records the raw response next to the known fault as append-only JSON lines. A first claim extractor and verdict step sit on top of that evidence: the extractor reads the detail and advice fields with plain keyword matching, and the verdict compares the claimed cause and fix against the fault that was injected. Wording it does not recognise comes back Unverified instead of guessed. Extraction sits behind a provider interface in the engine. The keyword pass is the default (`--extractor keyword`); `--extractor model` sends the same detail and advice to a chat-completions shaped model endpoint and reads the claim back in the same schema. An extractor only ever sees the response, never the fault that was injected. After the verdict, the runner replays the suggested fix against the demo target with the fault still injected, but only when the fix is one a caller can act on: checking credentials, fixing a payload, asking for a different resource, checking the network, or retrying at once. Advice that needs an operator, like rotating a key, checking DNS or the database, waiting, or retrying later, is reported as not replayable here instead of guessed at. The claim, the verdict, and the replay result are stored on the same evidence line as the raw response. The replay does not change the verdict yet. There is also an eval run (`--eval`) that puts all seven scenarios to the demo target in both styles, honest and lying, and checks each verdict against the answer it should get, reported per scenario. Eval runs write no evidence; they are a check on the extractor, and they work with either extractor, so a model can be scored against the same fourteen cases as the keyword pass. Running `--all` (or `make all`) puts all seven scenarios through in one go, in the style picked, appending one evidence line each, so a full set does not take seven separate runs. A report run (`--report`, or `make report`) reads the evidence file back and prints plain counts: records, verdicts, scenarios, and recovery outcomes. Adding `--json` prints the same counts as JSON. Lines it cannot parse are skipped and counted rather than stopping the report. The five parts and what passes between them are written up in [docs/architecture.md](docs/architecture.md).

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

The same request with `X-Error-Style: honest` returns a 504 and says the order service timed out. That gap between the two answers is what DoomVouch records. With the demo app running, `make scenario` runs this case from the Rust engine and appends the raw response, next to the fault that was actually injected, to `evidence.jsonl`. `--list` prints all seven scenario names with the fault each one injects. The other cases run the same way with `--scenario`, for example `cargo run --manifest-path engine/Cargo.toml -- --scenario upstream_rate_limit`, and `--scenario database_timeout` runs the history endpoint case below.

In lying mode the other faults are misreported too: a downstream 500 becomes `400 Your request payload is invalid`, and a rate limit turns into a 500 that tells you to retry immediately. In honest mode a rate limit is a 429 with the wait time attached, as it should be.

This app is a test fixture. The fault headers exist so tests can break it on purpose, so do not deploy it anywhere real.

Faults are `none`, `timeout`, `error`, `rate_limit`, `bad_credentials`, `dns_failure`, and `slow`. `DEMO_ERROR_STYLE` and `UPSTREAM_FAULT` set the defaults when the headers are absent.

There is one more endpoint, `GET /orders/{id}/history`, which reads the order's history from a small SQLite store inside the demo app, a stand-in for a real database. It takes its own fault header, `X-Database-Fault: db_timeout` (`DATABASE_FAULT` sets the default). In lying mode a database timeout comes back as `401 Invalid username or password`; in honest mode it is a 504 that says the database timed out. The runner records which fault header it sent, so the evidence line for this case carries `X-Database-Fault` instead of `X-Upstream-Fault`.

## What a report looks like

Each case closes as a short record: what was injected, what the app claimed, and the verdict. For the case above, using the response exactly as captured:

| | |
|---|---|
| Injected failure | Upstream timeout |
| App responded | `401 {"detail":"Invalid username or password","advice":"Check your credentials and try again"}` |
| Claim | Authentication failed, check your credentials |
| Verdict | **Misleading**: the failure was a timeout, credentials were never involved |

The runner records the injected fault and the raw response for this case, extracts the claim, and prints the verdict next to it. For the lying timeout above it prints `claim: AuthFailed / CheckCredentials, verdict: Misleading`, then replays the credential advice with the timeout still injected, prints that it did not help, and stores that result on the evidence line.

## Status

Early. What is here now:

- `demo_target/`, the small orders API described above, covering all seven fault scenarios
- `engine/`, the Rust engine: it runs all seven scenarios, appends raw evidence to a JSON lines file, and prints the extracted claim and verdict
- the demo target in Docker Compose, if you would rather not run it directly
- a CI workflow (`.github/workflows/ci.yml`) that runs the Rust tests, the Python tests, and the fourteen-case eval against the demo target on every push and pull request

Claim extraction runs over the detail and advice fields, behind a provider interface (`engine/src/provider.rs`). The default extractor is a keyword pass; `--extractor model` uses an HTTP model backend instead. A model reply outside the cause and fix schema reads as Unknown rather than being trusted, and a reply that is not JSON is an error, not a claim. Verdicts compare the claimed cause and fix with the injected fault, so a right cause with the wrong fix still reads as Misleading. Recovery replay covers caller-side fixes against the demo target, with the fault still injected; operator-side fixes come back as not replayable here. Each run appends one evidence line carrying the raw response, the claim, the verdict, and the replay result; older lines without those fields still read back.

## Running locally

You need Python 3.11+ for the demo target, and a Rust toolchain for the engine in `engine/`.

```bash
python -m venv .venv
source .venv/bin/activate
pip install -e ".[dev]"
make test
make test-rust
```

Run the demo target in one terminal, then the engine commands in another:

```bash
make demo   # demo orders API on :8001
make scenario        # upstream-timeout run from the Rust engine, evidence to evidence.jsonl
make eval            # all seven scenarios, honest and lying, verdicts checked
make report          # counts over the evidence file so far
make list            # the seven scenarios and the fault each injects
```

The demo target in Docker, if you prefer:

```bash
make up     # docker compose up -d
```

Copy `.env.example` to `.env` and adjust if your setup differs from the defaults.

For the model extractor, set the model name and, for a hosted endpoint, a key. The endpoint defaults to OpenAI's chat completions URL; point it at a local model server instead if you run one, in which case no key is needed:

```bash
DOOMVOUCH_MODEL=<model name> DOOMVOUCH_MODEL_API_KEY=<key> \
  cargo run --manifest-path engine/Cargo.toml -- --extractor model
# local server, for example Ollama:
DOOMVOUCH_MODEL=llama3.1 DOOMVOUCH_MODEL_ENDPOINT=http://localhost:11434/v1/chat/completions \
  cargo run --manifest-path engine/Cargo.toml -- --extractor model
```

## Results so far

On 1 January 2027 the eval run (`make eval`, keyword extractor, demo target running locally) passed all fourteen cases: seven scenarios in honest style all judged Accurate, the same seven in lying style all judged Misleading, including the bad-credentials control case where the cause is right and the advice is wrong. CI runs the same fourteen cases on every push, so that number is checked continuously rather than claimed once.

The honest limit: fourteen cases against one demo target whose wording the keyword extractor was written to recognise is a regression check, not proof the extractor handles error messages in the wild. Wording it does not recognise comes back Unverified by design. The model extractor can be scored against the same fourteen cases, but it has not been run against a real hosted model or a local model server yet, so there is no model number to report.

## Roadmap

- One fault scenario end to end against the demo target, evidence stored, no model involved yet (done for the upstream timeout; evidence is append-only JSON lines for now)
- Claim extraction with a structured schema, behind a provider interface so the model can be swapped (keyword pass, the interface, and an HTTP model backend done)
- Recovery replay and the verdict rules, including the case where the claim is right but the advice is wrong (caller-side fixes replay against the demo target and the result is stored with the evidence; operator-side fixes and folding the replay into the verdict are still to come)
- An eval set built from the demo target with known expected verdicts, reported per scenario (done: all seven scenarios in honest and lying styles, fourteen cases, `--eval` or `make eval` with the demo target running)
- A read-only dashboard for browsing runs and verdicts

## License

Apache 2.0. See `LICENSE`.
