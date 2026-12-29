# Crewbit — Performance & Resource Budget
These are proposed production acceptance budgets, not measured results. Design v1.3 prototype reported 405,925 gzip bytes JS (target ≤150,000), local LCP 144–272ms (not comparable to production), standalone 1,974,653 B. Do not report those as production. Use GitHub Actions for compilation and full CI to preserve tiny VPS.

## Reference profile
Production release build, TLS reverse proxy, Ubuntu Linux VPS 2 vCPU / 4 GiB RAM / SSD (record CPU/arch/OS/runtime versions and storage), Rust server + static web + local SQLite; no compile, optional agent runtime or hosted LLM in Crewbit RSS numbers. Separate optional co-located agent tests (Hermes/OpenCode/Codex as configured); record provider network/cache latency separately. Browser Chromium stable pinned in CI with defined 4x CPU throttle, ~10 Mbps download / 100 ms RTT as proposed reproducible profile; Lighthouse mobile preset with pinned settings, 3 cold runs, median and worst; record machine/profile and compare same environment. 1440×900 and 390×844 alongside mobile. Build assets gzip using reproducible compression; sum only JS initially required for login/overview, lazy editor measured separately incl incremental JS. Distinguish decimal KB from MiB.

| Metric | Goal / measurement |
|---|---|
| Crewbit idle RSS | ≤50 MiB after 5-minute idle, measure process RSS plus separate cgroup memory including child/service overhead |
| Normal Crewbit RSS | ≤150 MiB p95 during dashboard + single task orchestration with mock external I/O; separate Argon2 peak |
| Idle CPU | ≤1% of one core averaged 5 min, explicitly report CPU basis |
| Stripped backend binary | ≤50 MiB (report embedded frontend/bundle separately) |
| Local API P95 | ≤50ms for common reads at 10 concurrent clients, steady 60s; exclude external calls, auth hash |
| Local API write P95 | proposed ≤150ms for task/draft writes with short transaction/outbox; no external call before 202 |
| Initial JS | ≤150,000 B gzip per entry login and overview; report CSS/fonts/images and total transfers |
| Lighthouse Performance | ≥95 median prescribed profile; record settings, repeatability |
| LCP | ≤1.5s median cold profile on overview/login; report p75/worst, no fake target |
| Editor | proposed edit latency p95 ≤50ms, drag responsive ≥30fps representative 500 nodes; measure with browser perf |
| Memory stability | no monotonic listener growth; heap after GC 12 cycles and 30-minute soak, report measured trend |
| Recovery | stale worker detected within configured thresholds; no duplicate side effects; restore known checkpoint |
| DB/queue | bounded under fixture load, no lost jobs; no unbounded logs/events or heap |

## Scenarios and reporting
Synthetic scale: 100 projects, 10k tasks, 1k PR/version refs, 100k redacted log events, 500-node editor (limit test 5k nodes), queue 50 with one worker; 1/2 concurrent agents only after guard validated. Run clean idle with all optional integrations disabled and WAN unavailable; local project persistence, native FTS5/edit with no vault, dashboard concurrent reads/writes, task lifecycle through mock adapter, SSE reconnect 10 clients and slow client, editor interactions/zoom/mobile, knowledge FTS5, CI log filtering, budget and resource pressure, restart/backup restore, 30-minute soak. Track p50/p95/p99 and errors/timeouts separately; no benchmark external LLM cost/latency without permission. Record timestamps, commit, OS/hardware, tool versions, dataset, exact command, repetitions, coverage, median/peak RSS/CPU/IO/disk, result, raw redacted artifacts. Keep generated benchmark results external/CI, track scripts and aggregate reports as intentionally curated docs only.
Optimize before increasing VPS: route lazy loading, local fonts/subsets/compact logo, tree render/RAF, paginated logs, FTS/indexes, SQL EXPLAIN, bounded caches/queues, connection pool sizing, static gzip/br proxy, compression and retention. Avoid degrading security/UI to hit metric. Failed targets block production release or require explicit owner waiver with risk, mitigation, follow-up issue. No performance claims before measurements.

## Attribution integration resource guard (1.3)
Benchmark disconnected/native and supported local SCM paths separately. Co-author trailer parsing/consent and public manifest local only; bounded GitHub author verification/GraphQL page limits and Contributors polling with rate limit/backoff, cache only nonsecret observations. No vendor endpoint, broker, extra service or boot-time identity calls. Optional user-owned App token mint latency reported separately when configured; no mandatory runtime dependency. Record actual resource results rather than claim new numbers.

## Scheduler overhead, preliminary (#207 Slice 2)
Measured on Apple M3 Pro, macOS 26.7, release build; **preliminary** — the 1/10/50/100-member end-to-end benchmarks belong to Slice 3. Release binary 9,063,664 → 9,346,416 B (+282,752 B); idle RSS 9.1–10.9 MiB with the scheduler running (Slice 1: 9.9 MiB); idle CPU time 0.01 s over 12 s; startup ≈ 55 ms warm (Slice 1: 67 ms, within noise); initial JS gzip 131,330 → 131,355 B, CSS 39,183 → 39,329 B. With 100 automatic members all due at once, Stage A evaluation costs ≈ 0.4 ms per member (40 ms for all 100, bounded to 16 per tick) and an idle planning tick ≈ 0.6 ms, with 0 Engine processes, 0 provider requests and 0 executions (`cargo test --release -p crewbit-server --test crew_scheduler -- --ignored --nocapture`). With nothing due the loop waits on a notification (no polling); the only timer is a one-hour safety cap.

## Task continuity measurements (#207 Slice 3b)
Apple M3 Pro, macOS, release build, local SQLite, fixture data (the 2 vCPU / 4 GB reference host was NOT tested). `cargo test --release -p crewbit-server --test task_continuity -- --ignored --nocapture`: checkpoint-bearing progress report p50 152 µs, p95 245 µs, max 1.9 ms (200 sequential reports); progress read 24 µs; artifact/repository inspection 33 µs; ≈3.5 KB per revision snapshot (20-step Task), live row ≈3.2 KB. Continuation context block capped at 3,500 chars. Idle server (no Crew): RSS 11.2 MiB, CPU 0.0 %. Release binary 9,628,736 B (was 9,346,416 B). Web entry chunk 132,860 B gzip (no web source changed in this slice). Claim latency and the 1/10/50/100-Crew idle benchmarks are Slice 3c.

### Corrective pass measurements (#207 Slice 3b, second commit set)
Same host and method as above (Apple M3 Pro, release, fixtures; reference 2 vCPU / 4 GB NOT tested), against the first Slice 3b baseline: progress report p50 169 µs / p95 249 µs (was 152 / 245 µs); progress read 25 µs; artifact/repository inspection 44 µs; **cumulative Task budget check 23 µs** (derived from `crew_executions`, runs inside the claim transaction); **working-tree capture 24 ms** for a repository with 21 changed files (two bounded `git` processes, only at the end of an execution and before a continuation; nothing runs for an idle Heartbeat); idle server RSS 10.7 MiB (was 11.2), CPU 0.0 %; release binary 9,695,008 B (+66,272 B); web entry chunk unchanged at 132,860 B gzip (no web source changed). No material regression; no new background worker, dependency or inference call.
