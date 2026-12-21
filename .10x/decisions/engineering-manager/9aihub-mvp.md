# EM — 9aihub-mvp
Wave 0 (lead): workspace skeleton, hub-ir, contracts (todo!() bodies).
Wave 1 (parallel agents, each owns one area, separate CARGO_TARGET_DIR):
- A translate · B squeeze · C registry+router · D store · E connect · F desktop UI (Tauri + React)
Wave 2: hub-server + CLI integration (lead).
Wave 3 (parallel): QA+security review agent · CI/README/release agent.
Risks: parallel compile contention (4 cores); IR gaps found late → lead owns hub-ir changes.
