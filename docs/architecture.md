# Architecture

DoomVouch is a modular monolith. Five parts, each with one job, passing plain data to the next. Nothing here is a separate service, and nothing needs to be until a real limit shows up.

## The five parts

| Part | Job | Today |
|---|---|---|
| Fault injection | Break the target in a known, repeatable way | Partly: the demo target accepts faults per request (`timeout`, `error`, `rate_limit`, `bad_credentials`, `dns_failure`, `slow`, plus `db_timeout` on the order-history endpoint, which reads from a small SQLite store). The scenario runner (`doomvouch/scenarios.py`) drives one of them, the upstream timeout, end to end. The other five are not wired into the runner yet, and there is no support for arbitrary APIs yet. |
| Evidence collection | Record the request, the response, and anything the app says about what went wrong | First slice: each runner run appends one JSON line (`doomvouch/evidence.py`) with the scenario, the known fault, the request, and the raw response. Append-only, so later runs never rewrite earlier evidence. No database yet. |
| Claim extraction | Pull the diagnosis and the suggested fix out of the error response, in a fixed schema | Not built. Planned behind a provider interface so the model can be swapped. |
| Recovery verification | Replay the suggested fix in an isolated setup and see if it helps | Not built. |
| Reporting | Store the run and issue the verdict with its evidence | Not built, apart from the report format fixed in the README. |

The main package (`doomvouch/`) is currently a FastAPI skeleton with a health endpoint and environment-based config. Postgres and Redis are in Compose for local development, waiting for the parts above to need them.

## What flows between them

One scenario run, start to finish:

1. A scenario definition: target endpoint, the fault to inject, and what a correct diagnosis would look like.
2. Evidence: the raw request and response, status code, and response body, stored unchanged.
3. A claim: the cause the app named and the fix it suggested, extracted from the evidence into a fixed schema. The raw evidence stays attached, so a claim can always be checked against the words that produced it.
4. A recovery result: whether replaying the suggested fix changed anything, recorded as what was run and what came back.
5. A verdict: Accurate, Unverified, or Misleading, decided by comparing the claim against the known fault and the recovery result. Unverified is a normal outcome, used when the evidence does not settle it.

## Decisions worth noting

- The injected failure is known in advance, so verdicts compare a claim against a fact, not against another opinion. The model's only job is extraction; it does not decide verdicts.
- Evidence is stored before anything interprets it. If extraction improves later, old runs can be re-checked against the same responses.
- Fault injection only ever runs against targets set up for testing, like the demo app in this repo. There is no mode for pointing it at a system somebody depends on.
