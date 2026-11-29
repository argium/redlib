# Slice 9: OAuth recovery and process exit — Task List

- **Status:** Ready for fixture review; replay blocked until the response contract is substantiated
- **Author:** Argi
- **Created:** 2026-11-29
- **Language:** Rust
- **Source:** [Slice 9 (M9.1–M9.2)](./plan.md#slice-9-s9-prove-refresh-recovery-and-close-the-process-exit-gap-if-practical)

## Summary

The OAuth tests demonstrate refresh decisions in isolation, not that the running service survives a refresh failure. Check the process boundary with realistic auth replies around an explicitly synthetic failure. If startup replay is already usable, reuse it to check the process exit code on a busy port.

The [specification](./spec.md#acceptance-criteria) owns the scenarios. Follow the [shared replay and regression gates](./plan.md#follow-up-offline-integration-regressions). No live run is needed or authorised by these tasks.

## Starting Context

- `src/main.rs:416` owns startup; it authenticates before binding. `tests/startup_config.rs:32` shows bounded subprocess checks; `tests/healthcheck.rs:9` shows loopback stubbing.
- `src/client.rs:565` owns the authenticated JSON request and refresh trigger. `src/oauth.rs:302` owns runtime refresh; `src/oauth.rs:661` tests failure cooldown in-process.
- `src/server.rs:992` verifies the server-level bind error, not the exit code of the executable.
- The [explicit Cargo selection](../../.cargo/config.toml) and the non-default feature in [Cargo.toml](../../Cargo.toml) exist locally and are uncommitted.

## Tasks

### Task 9.1: Qualify the startup and refresh exchange

- **Supports:** M9.1 and conditional M9.2. No qualifying startup or refresh fixture has been identified in this planning pass; this task checks existing evidence.
- Use [the OAuth task](./tasks-slice-1.md) to identify the wire exchanges. Qualify startup and recovery responses and the response that triggers refresh on the real client path. Annotate the failures injected during refresh as synthetic, including which auth attempts the script fails. Don't claim that the failure sequence was observed on Reddit.
- **Verify:** Each non-injected reply has a source and version/date or recorded limits, and the fixture can distinguish startup, failed refresh and recovered auth. Defer Task 9.2 if this cannot be substantiated. Reuse Slice 8's replay setup if it landed; this slice need not wait for Slice 8's evidence.

### Task 9.2: Prove the process survives and can serve content again

- **Supports:** M9.1. **Blocked by:** Task 9.1.
- **Location:** `tests/` subprocess integration coverage and the minimum test-only routing to local auth/API endpoints. Keep the binary's public endpoints and production refresh policy unchanged. Synchronise on observed requests and scripted replies; if necessary, use a test-only delay or clock seam rather than weakening the cooldown or using sleeps.
- **Red assertion:** Establish successful startup before injecting the refresh failure. After the fake observes refresh, require the process to remain alive and answer a local request. The pre-fix process must terminate because runtime refresh fails, not because startup failed or an unexpected request went unmatched.
- **Green assertion:** The same trial on the fixed revision keeps the process alive. After valid auth resumes, a later upstream-backed response contains the expected content; an error page or a local health response alone does not demonstrate recovery.
- **Verify:** Run only `cargo test --locked oauth_refresh_recovery_replay` on both revisions. Record the subprocess outcome, scripted exchanges consumed and recovery result. If the baseline failure is unrelated, record the case as unproven.

### Task 9.3: Check the busy-port exit code if startup replay is already usable

- **Supports:** M9.2. **Blocked by:** The offline startup fixture from Task 9.2.
- **Location:** Existing subprocess-test pattern in `tests/startup_config.rs`. Hold a loopback port open while the binary starts. Assert that the child reports a bind failure and exits non-zero, and that the expected startup responses were used. An authentication failure must not pass the assertion.
- **Verify:** Run only `cargo test --locked occupied_port_exits_nonzero` on both revisions. The expected baseline result is the same bind error with a zero exit status. If it already exits non-zero, report no reproduced regression. Skip this task if it would require changing production startup.

### Task 9.4: Check the boundaries and the live selector without running it

- **Supports:** M9.1, conditional M9.2 and the spec's live-service isolation rule. Discovery is independent of fixture availability; apply the replay checks only to cases that proceeded.
- Record the named Rust checks that ran and their outcomes on both revisions. These are the executable process assertions; there is no living Gherkin feature for this follow-up. Confirm local-only replay, bounded teardown, and no contact during startup or teardown. Record any unavailable external-egress isolation check as unverified.
- **Verify selection only:** `cargo test --locked --lib -- --list` and `cargo test --locked --lib -- --include-ignored --list` must select no live cases. `cargo test-live-reddit -- --list` must select 19 live cases and no offline cases. Do not run that alias without `-- --list` under this task.
- **Verify scope:** No `justfile` is part of the merge candidate. Keep the Cargo-only opt-in in the remaining audit PR; do not broaden the test execution or add a new live scenario.
