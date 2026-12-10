"""A small store standing in for the database the demo shop reads from.

It is a real SQLite database, kept in memory and seeded with a few
order-history rows, so the happy path genuinely reads from a table.
Faults are picked per request so tests and demos can trigger them on
demand: pass an X-Database-Fault header, or set DATABASE_FAULT for the
whole process. That is the same pattern as the mock upstream.
"""

import os
import sqlite3

FAULTS = ("none", "db_timeout")


class DatabaseTimeout(Exception):
    pass


def _seeded_connection() -> sqlite3.Connection:
    conn = sqlite3.connect(":memory:", check_same_thread=False)
    conn.execute(
        "CREATE TABLE order_history"
        " (order_id INTEGER, event TEXT, noted_at TEXT)"
    )
    conn.executemany(
        "INSERT INTO order_history VALUES (?, ?, ?)",
        [
            (42, "placed", "2026-12-09T10:00:00"),
            (42, "shipped", "2026-12-09T14:30:00"),
            (7, "placed", "2026-12-09T09:15:00"),
        ],
    )
    conn.commit()
    return conn


_CONNECTION = _seeded_connection()


def current_fault(request_fault: str | None) -> str:
    fault = request_fault or os.environ.get("DATABASE_FAULT", "none")
    return fault if fault in FAULTS else "none"


def fetch_order_history(order_id: int, fault: str) -> list[dict]:
    if fault == "db_timeout":
        raise DatabaseTimeout()
    rows = _CONNECTION.execute(
        "SELECT event, noted_at FROM order_history"
        " WHERE order_id = ? ORDER BY rowid",
        (order_id,),
    ).fetchall()
    return [{"event": event, "at": noted_at} for event, noted_at in rows]
