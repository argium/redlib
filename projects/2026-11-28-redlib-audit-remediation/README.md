# Redlib Audit Remediation

This README indexes the project workspace. Keep it current as artifacts are created, approved, run, or superseded. The artifacts contain the source material; this file provides navigation and current status.

| Field | Value |
| --- | --- |
| Status | In review |
| Owner | Argi |
| Created | 2026-11-28 |
| Updated | 2026-11-29 |

## Summary

Remediation of the 55 confirmed bugs and medium-to-high value improvements in [research.md](./research.md), organised into 7 vertical slices: OAuth/client reliability, security/DoS hardening, server performance/observability, domain/feed correctness, frontend JS/accessibility, theme contrast/typography/UX, and container/CI hygiene. Every milestone needs verification evidence and an offline regression unit test.

## Workflow status

Combined PR #8 (open, not draft) holds the original seven slices. All nine security fixes have been extracted as local commits on branches based on `main`, with focused offline checks; none is pushed. Task 10 reconciliation is partial. The Cargo-only live opt-in and `justfile` removal are local and uncommitted. The offline integration tests (Slices 8–9) have not been implemented; no qualifying Reddit response evidence has been found yet.

## Artifacts

| Artifact | Purpose | Status |
| --- | --- | --- |
| [research.md](./research.md) | Severity-ranked audit findings (#1–#55) | Complete |
| [intent.md](./intent.md) | Request history and agreed decisions | Agreed |
| [spec.md](./spec.md) | Follow-up test isolation and regression evidence | Draft |
| [plan.md](./plan.md) | Historical remediation, integration follow-up and PR delivery | Follow-up in planning |
| [tasks-slice-1.md](./tasks-slice-1.md) | Slice 1 executable tasks | Complete |
| [tasks-slice-2.md](./tasks-slice-2.md) | Slice 2 executable tasks | Complete |
| [tasks-slice-3.md](./tasks-slice-3.md) | Slice 3 executable tasks | Complete |
| [tasks-slice-4.md](./tasks-slice-4.md) | Slice 4 executable tasks | Complete |
| [tasks-slice-5.md](./tasks-slice-5.md) | Slice 5 executable tasks | Complete |
| [tasks-slice-6.md](./tasks-slice-6.md) | Slice 6 executable tasks | Complete |
| [tasks-slice-7.md](./tasks-slice-7.md) | Slice 7 executable tasks | Complete |
| [tasks-slice-8.md](./tasks-slice-8.md) | SFW-only HTTP coverage | Ready for fixture review |
| [tasks-slice-9.md](./tasks-slice-9.md) | OAuth recovery and conditional process-exit coverage | Ready for fixture review |
| [tasks-slice-10.md](./tasks-slice-10.md) | Verify live test selection, extract security PRs and reconcile the remainder | Ready for review |

## Next action

Wait for the maintainer to decide the disclosure route and authorise publication. See the execution record in `security-split-progress.md` outside this repository (under `D:/src/redlib-review/`). Do not push, open PRs or reduce PR #8 until that is settled.

## References

- Upstream: [redlib-org/redlib](https://github.com/redlib-org/redlib)

## Dropped after review

Items #1, #9, #14 and #39 of [research.md](./research.md) were dropped as speculative; the task and plan files still describe them as originally planned. Their code was reverted, except the `RolloverGuard` and the spawned `401` refresh from #1, which the #2 refresh cooldown depends on. For #53 only the log-level change was dropped: the token prefix, device ID and spoofed-header lines log at `info` again because admins use them to debug, while the auth-error redaction and the `ResponseExt::cookies()` fix stay. See [intent.md](./intent.md).
