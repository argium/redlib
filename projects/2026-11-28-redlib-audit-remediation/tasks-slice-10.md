# Slice 10: Security PR extraction and audit remainder — Task List

- **Status:** Ready for review; execution not authorised
- **Author:** Argi
- **Created:** 2026-11-29
- **Language:** Rust and GitHub Actions YAML
- **Source:** [Pull Request Delivery](./plan.md#pull-request-delivery), milestones D1–D3

## Summary

The combined draft contains security fixes alongside unrelated audit work. Extract each security fix with its existing regression coverage, then prove that the separate PRs and the remainder preserve the intended changes without duplicating them. The Cargo-only live-test opt-in stays with the remainder.

## Starting context

- The combined branch was at `a2dfd26`; the inspected `main` baseline was `ba116c1`. On execution, record the actual remote tips before using them. The published source still contains `justfile`; its deletion and the live gate are local changes. Record those separately in the ledger and leave the working copy intact.
- The current Cargo alias lives in `.cargo/config.toml` and selects only `live_reddit_` library tests under the non-default `live-reddit-tests` feature in `Cargo.toml`. CI runs its default test selection in `.github/workflows/pull-request.yml` without that feature.
- Follow [the repository test policy](../../AGENTS.md#testing). [Slice 8](./tasks-slice-8.md) owns the evidence-gated SFW HTTP case; [Slice 9](./tasks-slice-9.md) owns OAuth recovery and the optional process-exit check. No fixture is assumed to qualify yet.

## Tasks

### Task 10.1: Inventory the published source and local follow-up

- **Supports:** D1. **Blocked by:** Authorisation to start execution.
- Record the full `main` and draft PR #8 source SHAs and the checkout status. Use separate worktrees from the pinned base for extraction. Keep the published source and uncommitted changes intact.
- Start a split ledger with audit item, owning PR, source change, test, prerequisite and disposition. Use `git diff --name-status <base> <source>` followed by the affected-file diffs. Assign every source hunk and test to a single owner or record a deliberate exclusion. Do not copy entire mixed commits just because they contain a relevant fix.
- Classify each unpublished security item for disclosure before sending any drafts or details to a remote. If the maintainers' process has not been settled, keep that unit local and do not assume public posting is permitted.
- **Verify:** The ledger points to pinned revisions and accounts for source and local changes separately. A hunk with no owner or two owners is unresolved.

### Task 10.2: Verify the Cargo-only live-test selection in the remainder

- **Supports:** D2–D3 and the [spec's live-service isolation rule](./spec.md#acceptance-criteria). Can proceed independently of fixture qualification.
- Carry the existing alias, non-default feature, gated test definitions, docs and `justfile` deletion into the remainder, not into the security PRs. Keep normal CI on the default selection. Do not add a tooling dependency.
- **Verify discovery only:** `cargo test --locked --lib -- --list` and `cargo test --locked --lib -- --include-ignored --list` select zero live cases. `cargo test-live-reddit -- --list` selects exactly 19 live cases, once each, and zero offline cases, matching the inherited set recorded in the plan. Inspect the default CI command for absence of the feature and confirm `justfile` is absent from the candidate. Never execute the alias without `-- --list` under this task.

### Task 10.3: Extract and verify each security review unit

- **Supports:** D1–D2. **Blocked by:** Task 10.1. Publication also requires the applicable disclosure clearance and authorisation.
- Base each unit on the pinned `main`. Move the minimum implementation and the existing assertions together. If another change is essential, record its owner, verify that prerequisite separately and recheck the dependent unit on `main` once the prerequisite lands. Do not pull broad audit commits into a security PR to make it compile.
- Prefer existing focused tests. Use an HTTP/process integration check when it checks a boundary the unit tests miss. A missing SFW fixture does not hold up the standalone code review: record the gap and only include the replay if Slice 8 qualifies it. Do not add fake-Reddit cases to the other units without a specific coverage gap and relevant evidence.

<details>
<summary>⚙️ Technical details: ownership and focused checks</summary>

The selectors below refer to existing assertions in the combined source, except the conditional Slice 8 replay. For each Rust selector, use `cargo test --locked <selector> -- --list` to identify the intended case and then `cargo test --locked <selector>` for that case only. If discovery is empty or ambiguous, fix the selector; do not broaden it to run a suite. Reuse earlier revision-bound regression evidence only when the extracted assertion and relevant behaviour are unchanged. Where the source revision does not have the same test wiring, keep test-only wiring separate from the fix and record an unavailable comparison rather than counting a build or setup failure as a regression.

| Audit item | Extract from; leave behind | Focused check and observable outcome |
| --- | --- | --- |
| #4 | `src/settings.rs`, `src/utils.rs`, `src/server.rs`; keep request-body, decompressed-output and compressor-cache limits, not export/versioning | `dos_and_shortlink_limits_settings_form_body_is_capped_while_streaming`, `dos_and_shortlink_limits_encoded_restore_body_is_capped_while_streaming`, `dos_and_shortlink_limits_deflate_output_is_capped`, `dos_and_shortlink_limits_accept_encoding_variants_are_parsed_independently`: oversized input is rejected and compressor handling has no retained unbounded cache. Account for the cache removal separately from what the compressor assertion proves. Describe the output cap as closing a gap left by the original CVE patch. |
| #3 | `src/utils.rs` post rendering; no unrelated templates or accessibility work | `parse_post_code_fence_escapes_raw_html`, `parse_post_code_fence_keeps_spoilers_and_autolinks`: unsafe markup is escaped and ordinary formatting still works. |
| #5 | `src/utils.rs`, `src/settings.rs`, `src/subreddit.rs`; shared redirect handling and its callers only | `redirect_safety_rejects_offsite_targets`, `redirect_safety_escapes_fallback_body`, `redirect_safety_settings_update`, `redirect_safety_subscription_target`, `redirect_safety_quarantine_exception`: stay on site, preserve valid return paths and escape fallback markup. |
| #7 | `src/utils.rs` and affected post, listing, search and feed callers; keep filtering and fail-closed metadata together, not unrelated feed work | `sfw_only_enforcement_drops_nsfw_listing_posts`, `sfw_only_enforcement_ignores_show_nsfw_cookie`, `sfw_only_enforcement_user_metadata_fails_closed_without_over_18`, `sfw_only_enforcement_subreddit_metadata_fails_closed_without_over18`, `sfw_only_search_results_leave_out_nsfw_communities`: enforce instance policy despite the preference or missing metadata. Include `sfw_only_routes_replay` only after Slice 8's evidence gate. |
| #6 | `src/main.rs` address/flag handling; no generic process exit-code work | `startup_config_and_bind_false_env_does_not_enable_ipv4_only`, `startup_config_and_bind_explicit_address_is_kept_with_family_flag`, `startup_config_and_bind_conflicting_flags_are_errors`: explicit binding is preserved and conflicting options are rejected. |
| #8 | `src/config.rs`, startup config ordering in `src/main.rs`, `tests/startup_config.rs` and the operator note; no autoplay or #13 change | `startup_config_and_bind_rejects_malformed_toml`, `startup_config_and_bind_fails_on_dangling_symlink`, `startup_config_malformed_file_stops_startup_with_exit_1_and_names_the_file`, `startup_config_version_works_with_a_malformed_file`: invalid configuration cannot fall back silently, and version output remains available. |
| #45 | `src/server.rs` HTTP header-read timeout only; leave shutdown and logging out | `http1_header_timeout_closes_slow_clients`: the server ends the stalled local HTTP connection within the configured timeout. The existing loopback check is sufficient. |
| #53, redaction only | `src/oauth.rs` auth-error diagnostics; leave `ResponseExt::cookies()` and unrelated refresh changes in the remainder | `auth_errors_never_include_the_access_token`: the normal error diagnostic omits the token. Record that trace output may still include the raw response. |
| #11 | `.github/workflows/main-docker.yml`, the `Release Build` producer in `.github/workflows/build-artifacts.yaml`, and only the artifact handoff needed for the consumer | `actionlint .github/workflows/main-docker.yml .github/workflows/build-artifacts.yaml`. Review that failed upstream runs cannot reach publication and that a successful run consumes its own checked artifact and revision. If authorised workflow evidence without publishing is unavailable, report the failure/provenance path as not run; lint alone does not establish it. Record any dependency on the release artifact work before choosing the base. |

</details>

### Task 10.4: Reconcile the split and prepare the remainder

- **Supports:** D3. **Blocked by:** Completed ledger and verified local candidate diffs for Task 10.3. Updating the draft requires publication authorisation; a withheld security unit is recorded as such, not silently sent to the remainder for public review.
- Assemble the nine security units and the remainder on a temporary reconciliation branch in dependency order. Compare its resulting tree to the combined source with `git diff --name-status <source> <reconciled-tip>`. Explain each difference with a ledger entry (such as the Cargo-only live opt-in, `justfile` removal, follow-up cases that qualified, and planning docs). For a conflict in a shared file, inspect the final behaviour-bearing diff and rerun only the affected named checks.
- Check the remainder against its intended base. It must not reintroduce moved fixes or their dedicated tests; retain unrelated #33, the #53 cookie-header fix, the Cargo opt-in and eligible Slice 9 work. Use `main` for the published remainder. If the remainder needs an extracted fix, keep its candidate local, wait for that fix to land and retest against updated `main`; don't copy the fix back. Keep the source PR intact until this comparison is complete.
- **Boundary verification:** Check both `git diff --check <base>...<candidate>` and the ledger for each candidate; check the combined reconciliation as above. Verify the per-unit offline results from Task 10.3 and discovery from Task 10.2. There are no living Gherkin features for the delivery split. A missing or unrun check remains unverified.
- Only once approved, publish the allowed security PRs and update PR #8 to the audited remainder. Replace its description with remaining changes only and link only the extracted PRs cleared for disclosure. Keep withheld work in the private ledger; resolve exposure of any withheld material already in the combined PR with the maintainer before changing publication state. Confirm the remote PR diff matches the reconciled remainder; do not merge the original combined diff or rewrite a published branch without separate authorisation.
