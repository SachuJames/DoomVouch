# Architecture

DoomVouch is a modular monolith. Five parts, each with one job, passing plain data to the next. Nothing here is a separate service, and nothing needs to be until a real limit shows up.

## The five parts

| Part | Job | Today |
|---|---|---|
| Fault injection | Break the target in a known, repeatable way | Partly: the demo target accepts faults per request (`timeout`, `error`, `rate_limit`, `bad_credentials`, `dns_failure`, `slow`, plus `db_timeout` on the order-history endpoint, which reads from a small SQLite store). The Rust runner drives all six upstream faults and the database timeout end to end. The original Python runner (`doomvouch/scenarios.py`) still does the timeout case. There is no support for arbitrary APIs yet. |
| Evidence collection | Record the request, the response, and anything the app says about what went wrong | First slice: each runner run appends one JSON line with the scenario, the known fault, the request, and the raw response. Rust runs add the claim, verdict, and recovery result to that line once they are known; older lines without them still read back. Append-only, so later runs never rewrite earlier evidence. Both runners write the same JSON shape, so an evidence file stays readable whichever one produced a line. No database yet. |
| Claim extraction | Pull the diagnosis and the suggested fix out of the error response, in a fixed schema | Keyword matching over the detail and advice fields into a cause and a fix, behind a provider interface (`engine/src/provider.rs`), with an HTTP model backend behind the same interface (`--extractor model`). Unrecognised wording is Unknown, which verdicts treat as Unverified, and a model reply outside the cause and fix schema reads the same way. The model endpoint and key come from the environment; a local model server works too and needs no key. |
| Recovery verification | Replay the suggested fix in an isolated setup and see if it helps | First slice: caller-side fixes (check credentials, fix the payload, try a different resource, check the network, retry at once) replay against the demo target with the fault still injected, and the result is printed next to the verdict and stored on the evidence line. Operator-side fixes (rotate a key, check DNS or the database, wait, retry later) are reported as not replayable here. |
| Reporting | Store the run and issue the verdict with its evidence | Partly: the runner prints the claim and verdict for each run and stores both, with the recovery result, on the evidence line. An eval run (`--eval`) checks all seven scenarios in honest and lying styles against their known verdicts and reports each case, without writing evidence. A browsable report is not built yet. |

The engine is Rust. `engine/` is a small crate with the scenario runner and the evidence writer, and new engine work lands there. The Python package (`doomvouch/`) is still a FastAPI skeleton with a health endpoint and environment-based config, plus the original timeout-only runner. The demo target stays Python either way: it is the thing being tested, and a target can be written in anything. Postgres and Redis are in Compose for local development, waiting for the parts above to need them. CI (`.github/workflows/ci.yml`) runs the Rust and Python test suites and then the fourteen-case eval against the demo target, so a change that breaks a verdict fails the build; the workflow's first run is on the next push.

## What flows between them

One scenario run, start to finish:

1. A scenario definition: target endpoint, the fault to inject, and what a correct diagnosis would look like.
2. Evidence: the raw request and response, status code, and response body, stored unchanged.
3. A claim: the cause the app named and the fix it suggested, extracted from the evidence into a fixed schema. The raw evidence stays attached, so a claim can always be checked against the words that produced it.
4. A recovery result: whether replaying the suggested fix changed anything, stored on the same evidence line as what was run and what came back.
5. A verdict: Accurate, Unverified, or Misleading, decided by comparing the claim against the known fault. The recovery result sits next to it for now; folding it into the verdict rules is still to come. Unverified is a normal outcome, used when the evidence does not settle it.

## Decisions worth noting

- The injected failure is known in advance, so verdicts compare a claim against a fact, not against another opinion. The model's only job is extraction; it does not decide verdicts. The extractor never sees the injected fault, only the response, so it cannot lean on the answer.
- Evidence is stored before anything interprets it. If extraction improves later, old runs can be re-checked against the same responses.
- Fault injection only ever runs against targets set up for testing, like the demo app in this repo. There is no mode for pointing it at a system somebody depends on.
