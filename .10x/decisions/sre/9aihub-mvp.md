# SRE — 9aihub-mvp
Local app, so "SLOs" are product targets: added proxy latency p99 < 5 ms (measured 0.84 ms streaming after TCP_NODELAY), idle RSS < 30 MB (26.5 MB), zero panics killing the process (panic=unwind + squeeze guard).
Observability: /health (service signature), /api/status, Live SSE feed, `9aihub doctor [--network]`, RUST_LOG.
Runbook: port in use → another 9AIHub running (desktop attaches automatically) or use --port; all requests 429 → check Providers screen cooldowns; keys missing after OS change → `doctor` shows secrets backend; reset → delete config dir (NINEAIHUB_HOME).
