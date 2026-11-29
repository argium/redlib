# Redlib test isolation and regression evidence — Specification

| Field | Value |
| --- | --- |
| Status | Draft |
| Author | Argi |
| Created | 2026-11-29 |
| Language | Rust |
| Baseline | `a2dfd26` is the committed PR state before live-test isolation; `ba116c1` predates the audit fixes |

## Development Brief

Extend the existing audit remediation with evidence-backed offline integration tests and a distinct opt-in for the inherited live Reddit suite. The [delivery plan](./plan.md#pull-request-delivery) assigns the SFW case to its security fix and the other follow-up to the remaining audit PR. Do not introduce `just`. See the [audit intent](./intent.md) and [repository testing rules](../../AGENTS.md#testing).

## Problem Statement

The committed suite skips live Reddit tests with `#[ignore]`, but broad ignored-test selection can still reach them. The SFW-only and OAuth fixes have focused tests, but those tests don't establish how the real HTTP routes and client behave together. A fake with invented replies could give false confidence about both fixes.

## Solution

Exclude live cases from default test builds and expose them through `cargo test-live-reddit`. Use local, evidence-backed Reddit replies to check only regressions that need a real HTTP or process boundary.

## User Stories

1. As a Redlib contributor, I want to run the default tests without making requests to Reddit or any other external service.
2. As a maintainer, I want offline tests to distinguish regressions that existed before a fix from behaviour that is only possible in an invented fixture.

## Acceptance Criteria

```gherkin
Feature: Redlib test isolation and regression evidence

  Rule: Live-service tests require a distinct opt-in

    Scenario Outline: An offline selection cannot select the live suite
      Given the live Reddit profile is not enabled
      When a contributor discovers tests using <selection>
      Then none of the inherited live Reddit cases are selectable

      Examples:
        | selection                    |
        | the default test selection   |
        | all tests including ignored  |

    Scenario: The named live profile selects the inherited live suite
      When a contributor discovers tests with the named live Reddit profile
      Then exactly 19 live Reddit cases and no offline cases are selected

    Scenario: A general verification request does not authorise live testing
      Given the contributor has not explicitly requested the named live profile
      When automated verification is run
      Then no test contacts an external service, including during startup or teardown

  Rule: SFW-only mode applies at the HTTP route (#7)

    Scenario: An affected route returns only allowed items in SFW-only mode
      Given a Redlib instance configured for SFW-only mode
      And the selected route receives a listing containing an allowed item and an item marked NSFW
      When a visitor with the show-NSFW preference enabled requests that route
      Then the response succeeds and contains the allowed item
      And the response omits the item marked NSFW

  Rule: A failed runtime OAuth refresh does not take down Redlib (#2)

    Scenario: Redlib survives a runtime refresh failure
      Given Redlib has started with a valid token
      When a runtime refresh fails after the upstream rejects the token
      Then the Redlib process remains running and can answer a local request

    Scenario: An upstream-backed request succeeds after authentication recovers
      Given Redlib survived a failed runtime refresh
      And the upstream can issue a valid token again
      When a visitor makes a new request that needs a fresh Reddit response after refresh succeeds
      Then Redlib returns the expected upstream-backed content

  Rule: An occupied listen port is a process failure (#13, conditional coverage)

    Scenario: Startup reports a bind failure and exits non-zero
      Given startup can authenticate and the configured local port is already in use
      When Redlib starts on that port
      Then it reports the bind failure on standard error and exits with a non-zero status
```

## Behavioural Delta

There is no living feature file. At `a2dfd26`, live Reddit tests are compiled into the ordinary test build but ignored; broad ignored-test selection can run them. The test selection changes to an explicit, non-default Cargo profile. The integration cases establish regression evidence for existing fixes, not new route, OAuth or startup behaviour.

## Testing Seams

| Boundary | What to verify |
| --- | --- |
| Cargo discovery | Default local and CI test selection, including broad ignored-test selection, cannot select the live suite. The named profile selects only its 19 live cases. Discovery is not live execution. |
| Real Redlib HTTP router and outbound client | For #7, a successful response contains the allowed item's identifier and omits the NSFW item's identifier. An empty page or error cannot pass. Select the affected route using evidence; add more routes only for distinct, substantiated paths. |
| Redlib process and OAuth client | For #2, replay successful startup and later recovery; inject a clearly labelled, bounded refresh failure in between. Observe a local response while refresh is failing and an upstream-backed response after recovery. Keep existing production refresh behaviour. |
| Redlib process exit | Add #13 only if it can reuse an offline startup path without changing production startup. Confirm the failure is a bind error rather than an auth or config error. |
| Fixture conformance | For each replay, record an authorised observation or authoritative contract for the same endpoint and client path, with source, date or version, and limitations. Preserve the relevant request, response status, headers, body shape and reply order. Strip credentials and personal information. Reject unexpected requests and fail if required replies were not used; never fall back to a live endpoint. |
| Baseline and fixed revision | Use the same wiring and scenario on `ba116c1` and the fix. Record the expected failure: protected content present (#7), process terminates during refresh (#2), or zero exit after a confirmed bind failure (#13). An unrelated failure or passing baseline is not regression evidence. |

A rendered public page can establish what a visitor saw, not unseen Reddit API fields. An injected failure can prove Redlib's resilience, not that Reddit fails that way. Defer a case whose required response contract cannot be substantiated. A passing replay does not verify today's live Reddit behaviour.

## Out of Scope

- Adding a new live scenario or executing the inherited live suite without an explicit request for it.
- Adding `just`, changing production upstream configuration or retry policy, or building a general-purpose Reddit simulator.
- Re-testing startup auth failure, concurrent refreshes or repeated cooldown failures as part of this follow-up.
- Adding coverage for #38 or #47 unless a separate, concrete gap is established. Browser, container and release checks stay separate.

## Living Specifications

None for this follow-up. Acceptance is through focused Rust discovery, HTTP and process checks; no new Gherkin runner is required.

## Research

- [Ranked audit](./research.md), especially #7, #2, #13 and #36. The audit identifies what to investigate; it does not supply missing upstream response contracts.

## Open Questions

- Which affected SFW route and OAuth client path have confirmable response evidence? Choose neither by guesswork; investigate existing authorised evidence before committing to a fixture.
- **Delivery status:** The Cargo opt-in exists locally and discovery was checked. It is uncommitted and not in the PR. No live-service result is claimed.
