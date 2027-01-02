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

## Final #207 measurements at 1 / 10 / 50 / 100 Crew Members (Slice 3c)

**Environment (disclosed, not the reference profile):** Apple M3 Pro (arm64), macOS 26, release builds, local SQLite on SSD, `CREWBIT_SCHEDULER=on`, no Engine/Brain/provider/integration exists (so nothing can launch or bill; this is Crewbit's own overhead only). **The 2 vCPU / 4 GB reference host was NOT tested**, so these are measured results on a faster machine, not reference-profile acceptance; absolute latencies on the reference profile will be higher. **Baseline:** the final merged Slice 3b release build, commit `8d2c709` (tree identical to PR #211 head `32dbe63`), built in a separate worktree; same script, same host, run sequentially. Method: `scripts/bench_crew_scale.py` (standard library; creates N Scheduled 24/7 Crew Members with a 5-minute Heartbeat, idles 90 s, then samples 60 reads per endpoint and 10 concurrent clients × 20 reads). The deterministic in-process evidence (zero Engine launches, zero provider requests and tokens, no notifications) is `idle_crews_launch_nothing_at_1_10_50_and_100_members`.

| Crew | RSS idle (MiB) base → 3c | Idle CPU | Startup | DB bytes base → 3c | `GET /crew` p50/p95 ms base → 3c | `GET /crew-health` p50/p95 ms base → 3c | 10 clients on `/crew-health` p50/p95 ms base → 3c |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 1 | 31.4 → 31.1 | 0.000 % | 648 → 77 ms¹ | 5,234,384 → 5,292,064 | 0.65/1.74 → 0.68/2.01 | 0.68/1.08 → 0.67/1.23 | 2.65/5.25 → 3.24/7.52 |
| 10 | 32.3 → 32.6 | 0.000 % | 47 → 47 ms | 5,193,184 → 5,193,184 | 0.97/1.60 → 1.19/2.81 | 1.38/1.75 → 1.47/1.69 | 13.2/20.2 → 8.4/10.7 |
| 50 | 33.2 → 33.0 | 0.000 % | 62 → 48 ms | 5,271,008 → 5,415,208 | 2.9/7.0 → 3.0/5.4 | 4.1/4.4 → 4.2/4.6 | 37.0/52.6 → 38.0/53.2 |
| 100 | 33.2 → 33.2 | 0.000 % | 47 → 48 ms | 5,443,616 → 5,501,296 | 5.4/10.6 → 5.3/10.0 | 7.7/8.8 → 7.9/8.7 | 76.5/124.2 → 78.9/115.2 |

¹ first start after a fresh binary pays one-off OS page-in; the 10/50/100 rows are the steady figure. RSS includes the memory the allocator keeps after the owner's password hashing at setup (the idle process without any sign-in measured 10.7 MiB in the Slice 3b pass); the 50 MiB idle budget holds either way. Idle CPU was below the 0.01 s resolution of `ps` over 90 s in every run (budget ≤1 %). Scheduler wakeups were not instrumented separately: the scheduler is one task woken by a timer and by settle events, with no per-Crew worker; Heartbeat evaluations are counted as rows (below).

**Findings.** (1) No material regression against the Slice 3b baseline in any column (differences are within run-to-run noise). (2) **Budget miss, pre-existing and unchanged:** `GET /crew-health` returns the whole fleet's state per request (cost grows with Crew count, ~77 µs per member regardless of page size) and 10 concurrent clients on it reach p95 53 ms at 50 Crew and 115–124 ms at 100 Crew, above the ≤50 ms local-API p95 target for that synthetic load on this machine. It is identical in the baseline, so it is not a Slice 3c regression; the UI requests 24 rows at a time and polls only while an Execution exists, and one owner rarely issues 10 concurrent reads. Not fixed here (page-aware aggregation is a separate optimisation); the budget is **not** relaxed — it is reported as not met at 100 Crew × 10 concurrent clients. Sequential single-client p95 at 100 Crew is 8.7 ms.

**In-process production-path timings (release, `cargo test --release -p crewbit-server --test task_continuity -- --include-ignored idle_crews continuity_measurements --nocapture`)** — local heartbeat evaluation of an idle Crew Member (no actionable work, or blockers, exhausted budget, unavailable Engine; includes the SQLite writes it records), 5 evaluations per member, injected clock:

| Crew | Evaluations | Launches / provider requests / tokens / notifications | Heartbeat rows written | DB growth | evaluation p50 / p95 |
| --- | --- | --- | --- | --- | --- |
| 1 | 5 | 0 / 0 / 0 / 0 | 3 | 0 B | 510 µs / 1.46 ms |
| 10 | 50 | 0 / 0 / 0 / 0 | 14 | 0 B | 267 µs / 1.01 ms |
| 50 | 250 | 0 / 0 / 0 / 0 | 70 | 20,480 B | 274 µs / 562 µs |
| 100 | 500 | 0 / 0 / 0 / 0 | 140 | 69,632 B | 283 µs / 402 µs |

Other Slice 3b operations are unchanged by 3c (3c adds no write path): Task budget check 23 µs; working-tree capture 22.7 ms for 21 changed files (2 git processes; was 24 ms); progress report p50 173 µs / p95 292 µs; progress read 25 µs; inspect 43 µs. Not separately measured in this pass: due-event processing latency, Context Assembly latency/size beyond the existing bounded-context tests, Execution cleanup overhead, Brain Gateway overhead (no live Engine/Brain), claim latency under contention (the claim is covered functionally by the concurrency test, not timed). Those are listed as not measured rather than extrapolated.

**Binary and frontend.** Release binary 9,695,008 B (3b) → 9,711,680 B (+16,672 B). Initial JavaScript (`scripts/benchmark.py`, entry + static imports, gzip level 9): 132,860 B (3b) → **135,489 B (+2,629 B)**, budget 150,000 B (14,511 B headroom); CSS 39,354 B gzip. The panel, Execution context and Continue dialog are lazy chunks; the increase is the notification/Kanban/Crew/Health wiring in the entry chunk.

## Crew listing queries (#213)
The Crew listing behind `GET /crew`, `/crew-health` and `/crew-schedule` now loads integrations, selected Models, Skills and direct reports once per request instead of about six queries per Crew Member. Same host and method as above (`scripts/bench_crew_scale.py`, release, Apple M3 Pro; **the 2 vCPU / 4 GB reference host was NOT tested**), `development` at `2a56203` against the change, milliseconds:

| Crew | 10 clients on `/crew-health` p50/p95, before → after | one client `/crew-health` p50 | one client `/crew` p95 |
| --- | --- | --- | --- |
| 10 | 9.1/11.1 → 3.7/8.1 | 1.52 → 1.20 | 3.07 → 4.12 |
| 50 | 36.2/49.4 → 11.0/16.9 | 4.54 → 3.73 | 6.29 → 4.38 |
| 100 | 78.5/107.1 → 18.6/25.8 | 8.50 → 5.02 | 10.13 → 5.61 |

The 100-Crew miss of the ≤50 ms p95 target recorded above is resolved on this machine. The response still covers the whole fleet, so its cost still grows with Crew count.

**Constrained two-core profile** (2027-01-02): Linux arm64 container on the same M3 Pro, memory limit 4 GB, `crewbit-server` pinned to two cores with `taskset`, load generator on other cores, `development` at `e0e5928` against `2a56203`, 100 Crew, 10 clients on `/crew-health`, three runs each:

| | p50 ms | p95 ms |
| --- | --- | --- |
| before (#213) | 60.2 – 61.8 | 88.3 – 98.1 |
| after | 26.0 – 26.8 | 34.0 – 37.3 |

Same pinned profile per Crew size, 10 clients, p50/p95 ms, before → after (single run): 1 Crew 4.9/8.4 → 5.1/10.2; 10 Crew 9.4/18.8 → 6.5/13.0; 50 Crew 33.2/44.4 → 14.2/24.7.

When the load generator has to share the same two CPUs (`docker run --cpus=2`) the after p95 is 59–61 ms (before: 174 ms), i.e. above the target. This approximates the 2 vCPU / 4 GB reference profile; Apple cores are faster than typical virtual CPUs and **no real VPS was measured**. The script now signs all clients in before timing any request, so password hashing is not counted as read latency.

## Recruitment approval, Slice A (#216)

Baseline `8ee03d8` (Slice 3c). Apple M3 Pro, release build, in-process production router and real SQLite (`cargo test --release -p crewbit-server --test crew_recruitment -- --include-ignored recruitment_measurements --nocapture`). The 2 vCPU / 4 GB reference host was **not** measured. Each Crew Member holds one pending proposal; latencies are single-run, in µs, and informational (no gate).

| Crew (= pending requests) | propose p50 / p95 | list (limit 25) p50 / p95 | detail (+readiness, history) p50 / p95 | approve (1 request) | Engine launches / provider requests / tokens | DB growth |
| --- | --- | --- | --- | --- | --- | --- |
| 1 | 938 / 938 | 106 / 214 | 205 / 314 | 698 | 0 / 0 / 0 | 0 B |
| 10 | 764 / 1,706 | 178 / 265 | 213 / 328 | 473 | 0 / 0 / 0 | 28,672 B |
| 50 | 526 / 587 | 301 / 437 | 334 / 436 | 618 | 0 / 0 / 0 | 163,840 B |
| 100 | 683 / 743 | 297 / 447 | 392 / 485 | 660 | 0 / 0 / 0 | 483,328 B |

Pending requests add no scheduler work, no per-Crew worker and no polling; the list is indexed and keyset-paginated (≤100/page). Concurrent approval correctness (10 simultaneous approvals → 1 Crew Member) is asserted by `concurrent_and_repeated_approvals_create_at_most_one_crew_member`. Slice A adds no frontend route. Initial JavaScript (gzip level 9): 135,489 B → **135,621 B (+132 B)**, budget 150,000 B. Release binary 9,711,680 B → 9,994,288 B (+282,608 B: recruitment service, owner API, tool contracts, migration).

Corrective (#216): the proposal and each decision now add one `notifications` row and one flag update inside their existing transaction; the table above was measured before this change and was not re-measured (the added work is two single-row statements per proposal/decision, no new polling, no per-Crew work).

## Recruitment approval UI, Slice B (#216)

Baseline `d8c08e6` (Slice A merged). Apple M3 Pro, `npm run build`, `python3 scripts/benchmark.py`; size-only, not production performance.

| Measure | Slice A | Slice B | Budget |
| --- | --- | --- | --- |
| Initial JS (gzip) | 135,621 B | 135,638 B (+17 B) | 150,000 B |
| CSS (gzip) | 39,399 B | 39,399 B | — |
| Release binary | 9,994,288 B | 9,994,288 B (the SPA is served from `web/dist`, not embedded) | — |

New code is lazy (gzip): `RecruitmentReview` 15,540 B, shared `recruitment` client 3,201 B, `RecruitmentList` 2,758 B, `TaskRecruitment` 1,965 B, `RecruitmentGrant` 1,403 B plus one small `recruitment` stylesheet; none is in the initial bundle. No new dependency. Runtime cost: the Crew page issues one `GET /crew-recruitment?status=pending&limit=11` on mount; the Notification Modal issues one bounded `limit=100` list plus the project list only while a recruitment notice is on the page; the review loads one detail (+ integrations/Skills/Crew lists it already needed elsewhere) on open. There are no timers or polling for pending approvals; an idle page costs zero requests and zero tokens. Not measured: the 2 vCPU / 4 GB reference host and interaction latency at 100 pending requests (the list is keyset-paginated at ≤100 and was measured server-side in Slice A).

## Hierarchical reporting, Slice C (#216)

Apple M3 Pro (11 cores, 18 GiB), release build, macOS. The 2 vCPU / 4 GB reference host was **not** tested (#215). Times in ms; 10 reports per Crew Member.

| Crew / reports | build total (per report) | idle pass | list | get | executive | manager | context | bytes/report |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 1 / 10 | 3.7 (0.37) | 0.26 | 0.14 | 0.04 | 0.3 | 0.2 | 0.3 | 819 |
| 10 / 100 | 18.2 (0.18) | 0.29 | 0.23 | 0.04 | 0.9 | 0.9 | 0.3 | 1433 |
| 50 / 500 | 103.4 (0.21) | 0.37 | 0.23 | 0.05 | 3.8 | 4.1 | 0.4 | 1572 |
| 100 / 1000 | 226.7 (0.23) | 0.47 | 0.24 | 0.05 | 7.1 | 8.1 | 0.4 | 1695 |

Release binary 10,210,288 B (+216,000). Initial JS gzip 135,655 B (+17; budget 150,000), CSS 39,399 B. Idle server with no Crew: RSS 12,976 KiB at 8 s and 9,760 KiB 60 s later, CPU 0.0 (not a five-minute idle measurement). Reporting issues no provider request and starts no new worker.

## Project Discovery, Slice B (#226)
Development host (Apple M3 Pro, 11 cores, 18 GB), release test build. Existing Slice A fixture measurements remain below. Slice B T01 size gate: initial JS gzip 135,970 B (budget 150,000), CSS gzip 42,387 B, release binary 11,007,456 B. Lazy chunks (raw): Discovery 149,012 B, CreateChooser 4,306 B. Idle release server with an empty store: RSS 9,168 KiB at 8 s and 6,016 KiB 45 s later, with no CPU time used in between (one sample on a busy host, not a five-minute idle measurement). **Not reference-profile (2 vCPU / 4 GB) evidence**; Engine start-up and live provider inference are excluded.

| Measurement | p50 | p95 |
|---|---|---|
| Draft creation | 0.64 ms | 1.15 ms |
| Draft and message page | 0.55 ms | 1.21 ms |
| Turn accepted (message stored, context assembled) | 4.3 ms | 7.4 ms |
| Turn complete with fixture Engine | 32 ms | 60 ms |
| Brief retrieval | 0.33 ms | 0.56 ms |

Context: 11,666 characters in the measured case. Database: about 16 KB per draft with one turn and an 11 KB brief.

## Project provisioning, Slice C (#226)
Development host (Apple M3 Pro, 11 cores, 18 GB), release build. Initial JS gzip 136,441 B (+471 over Slice B; budget 150,000), CSS gzip 42,387 B (unchanged), release binary 11,190,432 B (+182,976). The review UI is in the lazy Discovery chunk. Idle release server with an empty store, candidate against baseline `c55122a` started together: RSS 12,240–12,992 KiB against 12,432–12,928 KiB over six samples (30–68 s), CPU 0.0%; no measurable difference. Absolute RSS differs from the 6,016 KiB Slice B sample on both binaries, so that figure is not comparable across host conditions. **Not reference-profile (2 vCPU / 4 GB) evidence.**

Local work, 50 drafts, in-process requests (no network, GitHub or Engine):

| Measurement | p50 | p95 |
|---|---|---|
| Review preview | 0.16 ms | 0.20 ms |
| Create Project and initialize PRD (one transaction) | 0.59 ms | 0.80 ms |
| Repeated confirmation (returns the existing Project) | 0.14 ms | 0.17 ms |
| Project to discovery context (two reads) | 0.16 ms | 0.20 ms |
| PRD versions read | 0.08 ms | 0.11 ms |

GitHub network latency is not measured: no live repository was used.
