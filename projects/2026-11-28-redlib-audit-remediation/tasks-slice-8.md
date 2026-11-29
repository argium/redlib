# Slice 8: SFW-only HTTP regression — Task List

- **Status:** Ready for fixture review; replay blocked until the response contract is substantiated
- **Author:** Argi
- **Created:** 2026-11-29
- **Language:** Rust
- **Source:** [Slice 8 (M8.1)](./plan.md#slice-8-s8-prove-sfw-only-enforcement-through-the-http-routes)

## Summary

The existing tests exercise local SFW filtering but don't establish that an affected HTTP route applies it. First find evidence for one route, then use a loopback replay to check that the route excludes the restricted item without hiding legitimate content.

The [specification](./spec.md#acceptance-criteria) owns the scenarios. Follow the [shared replay and regression gates](./plan.md#follow-up-offline-integration-regressions). No live run is needed or authorised by these tasks.

## Starting Context

- `src/main.rs:221` builds the production router; `src/main.rs:736` shows how its existing tests serve it over loopback.
- `src/client.rs:47` initialises OAuth lazily and `src/client.rs:298` owns the outbound request. Serving a router over loopback does not, by itself, isolate upstream requests.
- `src/utils.rs:2049` and `src/search.rs:372` cover different parts of SFW filtering in-process. The [Slice 2 task](./tasks-slice-2.md) describes the route-wiring gaps.

## Tasks

### Task 8.1: Qualify one route and its fixtures

- **Supports:** M8.1.
- Inspect the SFW evidence in [research.md](./research.md) and [tasks-slice-2.md](./tasks-slice-2.md). Use those to identify candidate responses, not as proof of the wire contract.
- Choose one affected route only when existing authorised evidence supports the listing and any metadata requests on that route. Record method, path/query, status, relevant headers, shape, evidence source and limits. Retain one allowed and one NSFW item with distinguishable identifiers; scrub secrets and personal data.
- **Verify:** The fixture notes tie each used field to evidence for the same endpoint and client path. If any required response remains unsubstantiated, record the missing evidence and defer Task 8.2 rather than inventing the response.

### Task 8.2: Verify the regression across the HTTP boundary

- **Supports:** M8.1. **Blocked by:** Task 8.1.
- **Location:** `src/main.rs` router tests and the minimum test-only wiring at the outbound/auth boundary. Use the actual production handler and client; configure the instance in isolated test state. The loopback fake rejects unmatched requests, asserts that the case used its required replies and has no external fallback.
- **Red assertion:** Call the selected HTTP route with the visitor's show-NSFW preference enabled. Assert success, the presence of the allowed item's identifier and the absence of the NSFW item's identifier. On `ba116c1`, both items must be present in a successful response; a rejected request, auth error or blank page invalidates the run.
- **Green assertion:** With the same fixture and test-only wiring on the fixed revision, only the allowed item remains. Reuse the audit fix. A baseline that already filters correctly does not establish a regression on this route.
- **Boundary verification:** Run only `cargo test --locked sfw_only_routes_replay` on both revisions. Check the intended red/green outcomes, fixture use, external-network isolation and teardown. No living Gherkin feature applies; this Rust check owns the HTTP assertion. Record any unverified isolation separately from the result.
