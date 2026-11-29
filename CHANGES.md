# Changes

Audit remediation for Redlib `0.40.0`: 51 items, grouped by type and ranked by criticality within each group. Ten were split into separate pull requests, listed first; the remaining tables are this pull request. Numbers are the audit item numbers in [`projects/2026-11-28-redlib-audit-remediation/research.md`](projects/2026-11-28-redlib-audit-remediation/research.md).

**Criticality** is a judgement of impact times likelihood: **High** means real impact that is easy or common to hit, **Medium** means real but conditional or contained, **Low** means rare, cosmetic or hardening only.

**Verified** says whether the fix was tested against real or synthetic data:

- **real:** tested against real Reddit content, or against the real shipped files and artifacts as they run: a real Reddit response, a real Dockerfile build, the real bundled `hls.js`, the real stylesheet.
- **synthetic:** tested with made-up input: fixtures, hand-built requests or files, test doubles, or rendered fixture pages. This holds even when the run used the real binary or a real browser.
- **not verified:** read only, or never run.

**Existing test coverage** lists the automated offline tests that cover each change. Live-service tests are separate (`cargo test-live-reddit`).

- **unit:** calls a function, renders a template or runs a handler in-process, or runs a script in Node with fakes. No browser runs.
- **integration:** crosses a real boundary: it spawns the built binary (`tests/`), or talks to the real server or client over a loopback socket. Uses local inputs or fakes; no live services.
- **none:** no offline automated regression test identified.

Items #1, #9, #14 and #39 were dropped as speculative and are not listed.

## Delivered in separate pull requests (10)

These were split out of the combined branch and are not part of this pull request. Each is based on `main`.

| Rank | # | Issue | Criticality | Verified | Existing test coverage | Pull request |
|---|---|---|---|---|---|---|
| 1 | 3 | HTML injection in code-fence posts | High | real | unit | #12 |
| 2 | 7 | SFW-only mode bypass | High | synthetic | unit + integration | #16 |
| 3 | 5 | Open redirects | High | synthetic | unit | #14 |
| 4 | 4 | Memory exhaustion (cache, POST size, deflate bomb) | Medium | synthetic | unit | #13 |
| 5 | 6 | `IPV4_ONLY=false` overrides `--address` | Medium | synthetic | unit | #15 |
| 6 | 8 | Invalid `redlib.toml` silently ignored | Medium | synthetic | unit + integration | #17 |
| 7 | 11 | Container workflow publishes after build failure | Medium | not verified | none | #18 |
| 8 | 45 | No HTTP header-read timeout | Low | synthetic | integration | #11 |
| 9 | 53 | Auth error log can include the access token | Low | synthetic | unit | #10 |
| 10 | 36 | Live Reddit tests need an explicit opt-in | Medium | real | none | #9 |

## Security (1)

| Rank | # | Issue | Criticality | Verified | Existing test coverage | Why |
|---|---|---|---|---|---|---|
| 1 | 33 | Short-link IDs not validated | Low | synthetic | unit | Red test. |

## Bug fixes (28)

| Rank | # | Issue | Criticality | Verified | Existing test coverage | Why |
|---|---|---|---|---|---|---|
| 1 | 2 | Auth outage during refresh exits the process | High | synthetic | unit + integration | A fake Reddit replays recorded and observed token and API responses around an injected outage. The same test exits the process on `main`. |
| 2 | 12 | Dockerfile, compose and ubuntu healthcheck broken | High | real | none | Real Dockerfiles built in Podman. They failed before the fix and the images reached healthy after. |
| 3 | 15 | HLS recovery broken (`ErrorType` typo, endless retry) | High | real | unit | The real bundled `hls.js` exposes `ErrorTypes` only. The retry logic was tested with fakes. |
| 4 | 38 | Misleading Reddit error messages | Medium | real | unit | The real 403 now shows the "blocked" message. |
| 5 | 17 | Search breaks on `&`, `#`, `+`, `%` | Medium | synthetic | unit | Red tests. |
| 6 | 48 | Unencoded links, invalid and duplicate markup | Medium | synthetic | unit | Red tests and a markup checker. |
| 7 | 13 | Server errors exit `0` | Medium | synthetic | integration (partial) | A loopback test checks the bind error, not the binary's exit code. |
| 8 | 10 | GitHub unreachable causes panics | Medium | synthetic | integration | Loopback tests. |
| 9 | 29 | No outbound HTTP timeouts | Medium | synthetic | integration | Loopback tests. |
| 10 | 21 | Keyboard accessibility gaps | Medium | synthetic | unit | Chromium on rendered fixtures. |
| 11 | 22 | Low contrast across themes | Medium | real | unit | Computed on the real shipped stylesheet. |
| 12 | 23 | Layout breakage (rows, popup, navbar) | Medium | synthetic | none | Chromium on rendered fixtures. |
| 13 | 20 | Wiki shortcut drops the page | Medium | synthetic | integration | Red test. |
| 14 | 18 | Comment search matches HTML | Medium | synthetic | unit | Red test. |
| 15 | 25 | OpenSearch points at localhost | Medium | synthetic | unit + integration | The local server's `/opensearch.xml` was checked. |
| 16 | 28 | Config drift (`app.json`, autoplay default) | Medium | synthetic | unit | Key-name test. |
| 17 | 16 | RSS gating, escaping and `<link>` | Medium | synthetic | unit | Fixture XML read back with the `rss` crate. |
| 18 | 26 | Update checker `TypeError` | Low | synthetic | unit | Node test with DOM fakes. |
| 19 | 24 | Typography (px sizes, line-height, font loading) | Low | synthetic | none | Chromium. The font-loading part is read only. |
| 20 | 51 | `color-scheme`, reduced motion, forced colours | Low | real | unit | The real stylesheet was parsed for `color-scheme`. Reduced motion and forced colours were emulated on fixtures. |
| 21 | 43 | Relative `og:` URLs | Low | synthetic | unit | Red tests. |
| 22 | 52 | `highlighted.js` missing on image/video threads | Low | synthetic | unit | Render test. |
| 23 | 27 | `/info.txt` mismatched values | Low | synthetic | unit | Red test. |
| 24 | 50 | Invalid gallery items | Low | synthetic | unit | Red test. |
| 25 | 19 | `rewrite_emotes` mispairs emotes | Low | synthetic | unit | Hand-written fixture only. |
| 26 | 46 | Missing `Vary: Accept-Encoding` | Low | synthetic | unit + integration (static assets) | Header test. |
| 27 | 32 | No panic boundary | Low | synthetic | integration | Panicking test route. |
| 28 | 53 | `ResponseExt::cookies()` reads the wrong header | Low | synthetic | unit | `cookies()` test. Nothing calls it today. |

## Features and improvements (14)

| Rank | # | Issue | Criticality | Verified | Existing test coverage | Why |
|---|---|---|---|---|---|---|
| 1 | 34 | Request logs, `/healthz`, `--healthcheck` | Medium | real | unit + integration | The real binary served `/healthz`, and Podman containers reached healthy using a real Reddit OAuth token. |
| 2 | 37 | CI coverage, single release build, dependency pins | Medium | not verified | none | Static checks only (`actionlint`, Rust 1.89 check, lockfile unchanged). The workflows never ran. |
| 3 | 36 | Drop the 10 CI retries and add offline tests | Medium | real | none | The suite runs offline. The live-test opt-in is in a separate pull request. |
| 4 | 42 | Error, empty, gallery and copy feedback | Medium | synthetic | unit | Render tests and JS tests. |
| 5 | 41 | Mobile layout, touch targets, wide-mode width | Medium | synthetic | none | Chromium at several widths. |
| 6 | 35 | JS caching, `hls.min.js` only when needed | Medium | synthetic | unit + integration | Route and header tests. |
| 7 | 30 | Brotli quality 11 off the async threads | Low | not verified | unit | Never benchmarked. A test checks it runs off the executor. |
| 8 | 40 | Comment thread hierarchy and indent cap | Low | synthetic | unit | Chromium. |
| 9 | 47 | Coalesce duplicate fetches, cheaper lookups | Low | synthetic | unit | Counter test on a stand-in fetch. |
| 10 | 31 | `Preferences` built once per request | Low | not verified | unit | Never benchmarked. |
| 11 | 44 | Skip link and landmarks | Low | synthetic | unit | Chromium keyboard check. |
| 12 | 49 | Versioned settings export | Low | synthetic | unit | Old and new export tests. |
| 13 | 55 | Docker context and devcontainer | Low | real | none | Podman builds ran. The devcontainer was not tested. |
| 14 | 54 | Monospace stack, labels, theme names, reset | Low | synthetic | unit | Render tests. |

## Notes

- **Grouping:** #29 and #32 are under Bug fixes, though they could also count as hardening. #49 is under Features because versioning is its main purpose, not the emoji panic fix.
- **#53:** the log redaction is in a separate pull request. This one keeps the `cookies()` fix. The extra `info` logging of the token prefix and device IDs is unchanged, because admins use it to debug.
- **Real data:** only #3 and #38 used real Reddit content. #3 is real for the raw HTML passthrough in a real post and synthetic for the redirect payload. The other real items ran real files or artifacts (Dockerfiles, containers, `hls.js`, the stylesheet, the test suite), because the development machine's connection is blocked by Reddit's API.
- **Fake Reddit:** #16 adds a strict loopback fake of Reddit's API (`src/fake_reddit.rs`) and the SFW-only integration tests; this pull request adds the OAuth recovery test (#2). Its replies are recordings of real Reddit responses (PRAW's recorded traffic, and Redlib's own token exchange observed live on 2026-11-29) with identifying strings replaced; the one injected outage is marked synthetic. See `tests/fixtures/reddit/README.md` for each source and its limits. A passing test shows how Redlib handles those responses, not that today's Reddit sends them.
- **Mixed evidence:** where an item has both kinds, the row shows the one that supports its main claim. #24 is synthetic, and its font-loading part is not verified.
- **Not verified:** #30, #31 and #37 here, and #11 in its own pull request. #37's CI workflow changes never ran on GitHub.
