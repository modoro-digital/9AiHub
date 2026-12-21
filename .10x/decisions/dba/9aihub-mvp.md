# DBA — 9aihub-mvp
SQLite (bundled), WAL, synchronous=NORMAL, busy_timeout 5s, PRAGMA user_version migrations.
Tables: requests (RequestLog fields + local `day`; indexes ts_ms, provider, day), accounts (index provider).
Metadata only; upstream error text capped at 300 chars and redacted. Retention default 30 days, pruned at start and periodically.
Known: `day` frozen at insert timezone.
