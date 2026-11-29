# Reddit response fixtures

These files feed the fake Reddit in `src/fake_reddit.rs`. They come from **recordings of real Reddit responses** with identifying and content-bearing strings replaced. Some keep only the fields or posts that a test needs. The table notes those reductions. A test may combine replies from separate recordings; that's not a recording of the combined exchange. The one reply that is not a recording is marked **synthetic** below and in the test that uses it.

## Where each response comes from

Two sources: PRAW's recorded API traffic, and Redlib's own token exchange observed live.

**PRAW recordings.** [praw-dev/praw](https://github.com/praw-dev/praw) (BSD 2-Clause), `tests/integration/cassettes/`, at commit `2d2320d` (2026-11-26). PRAW is Reddit's most widely used API client library, and its integration tests record real exchanges with `oauth.reddit.com` (request, status, headers and body).

| Fixture | Recorded response | Recorded | Replaces |
| --- | --- | --- | --- |
| `listing_best_two_posts.json` | `GET /best?limit=100&raw_json=1`, status 200, in `TestFront.test_best.json`. Two of the 100 posts: `8h829z` (`over_18: false`) and `8h8pwt` (`over_18: true`). The listing envelope (`kind`, `modhash`, `dist`, `after`, `before`) is as recorded; `dist` is set to 2. | 2018-05-05 | post `title`, `author`, `permalink`, `url`, flair fields |
| `about_nsfw_community.json` | The `t5` thing `madaidan` with `over18: true`, from `GET /subreddits/premium/?limit=100&raw_json=1` in `TestSubreddits.test_premium__with_premium.json`. | 2020-06-27 | `display_name`, `url`, `title`, description and image fields |
| `api_401_invalid_token.json` | `GET /api/v1/me?raw_json=1`, status 401 with `www-authenticate: Bearer realm="reddit", error="invalid_token"`, in `TestAuthImplicit.test_implicit__with_invalid_token.json`. | 2016-08-08 | nothing |
| `about_sfw_community.json` | `GET /r/<TEST_SUBREDDIT>/about/?raw_json=1`, status 200, in `TestSubreddit.test_submit_image.json`. A `t5` reply with `over18: false`, reduced to the community fields used by the handler. | 2023-10-01 | `display_name`, `title`, `public_description` |
| `listing_popular_one_post.json` | `GET /r/popular/hot?limit=100&raw_json=1`, status 200, in `TestSubmission.test_hide_multiple_in_batches.json`. The fixture keeps the 33rd child, a non-NSFW text post, and sets `dist` to 1. It keeps the listing envelope and a subset of post fields for the RSS test. | 2026-04-13 | `after`, `modhash`, post `id`, `title`, `author`, `subreddit`, `permalink`, `selftext` and `selftext_html` |

By default, the fake uses the headers from the 2020 listing: `server: snooserv`, `content-type: application/json; charset=UTF-8`, `x-ratelimit-remaining: 423.0`, `x-ratelimit-reset: 411` and `x-ratelimit-used: 177`. The 2018 listing was recorded with different headers (only `content-type`, `server`, `x-moose` and `cache-control`). The allowed RSS test instead supplies the unmodified `content-type`, `server`, `cache-control` and rate-limit headers from each of its two cassettes at `2d2320d`. Those two dates come from the recorded `Date` headers.

**Observed live through Redlib's own client, 2026-11-29**, from the development network, with a throwaway probe that was not committed. The token values and session headers are replaced.

| Fixture | Observed exchange | Replaces |
| --- | --- | --- |
| `auth_mobile_loid_200.json` | `POST /auth/v2/oauth/access-token/loid` (the Android backend, `MobileSpoofAuth`): status 200, `content-type: application/json`, `cache-control: private, max-age=3600`, body keys `access_token`, `expires_in` (86399), `expiry_ts`, `scope`, `token_type` (`bearer`). The response also carried `x-reddit-loid` and `x-reddit-session`. | `access_token` (now `fixture-refreshed-token`), the two session header values |
| `auth_generic_401.json` | `POST /api/v1/access_token` with the installed-client grant (the web backend, `GenericWebAuth`): status 401, `www-authenticate: Basic realm="reddit"`, body `{"error":401,"message":"Unauthorized"}`. | nothing |

The web backend's request is the same exchange PRAW records for a read-only client (`device_id=...&grant_type=https%3A%2F%2Foauth.reddit.com%2Fgrants%2Finstalled_client`, `TestAuthImplicit.test_scopes__read_only.json`, 2016-11-26, which Reddit answered with `200` then). Reddit now answers Redlib's web backend with `401`.

## What these show, and what they do not

- A real Reddit listing is `{"kind": "Listing", "data": {...}}` whose `children` are `t3` things with a boolean `over_18`. A real community is a `t5` thing with `over18` (no underscore). Redlib reads both spellings, and the tests exercise both.
- **The listing was recorded for `/best`, and the fake serves it for `/r/all/hot.json`.** The recording is not of that exact request. As evidence that the shape carries over, a real listing recorded for `GET /r/popular/hot?limit=100&raw_json=1` on 2026-04-13 (`TestSubmission.test_hide_multiple_in_batches.json`) has the same `kind`, one more envelope key (`geo_filter`), 31 more post keys and two fewer (`parent_whitelist_status`, `whitelist_status`), every field Redlib reads for a post, and a boolean `over_18`. That 2026 listing has no NSFW post, so it cannot replace the 2018 one.
- **The community was recorded inside a listing, and the fake serves it as the reply to `/r/<name>/about.json`.** An `about` reply is the same `{"kind": "t5", "data": {...}}` thing. A real 2023 `about` reply (`TestSubreddit.test_submit_image.json`) has 17 more fields than the listing item (for example `allow_chat_post_creation`, `coins`, `should_archive_posts`). Redlib does not read them.
- **The allowed RSS replay combines two separate recordings.** The community metadata is from PRAW's test subreddit and the posts are from `/r/popular`. The fake serves them at Redlib's `/r/popular/about.json?raw_json=1` and `/r/popular/hot.json?&raw_json=1` respectively, not at the URLs in the cassettes. This tests that SFW-only mode serves a feed when the metadata permits it. It does not show that Reddit answered those two requests together or that it sends the same responses today.
- **Synthetic:** the `503` the mobile token endpoint returns during the first refresh in the OAuth recovery test is an injected outage. How Reddit's auth endpoint answers an outage has not been observed, so only the status is meaningful. The test shows Redlib survives such a failure, not that Reddit fails this way.
- **Not observed:** the mobile exchange's request body and headers are checked by the fake only for their shape (Basic credentials and a JSON body starting with `{"scopes"`), and Redlib addresses the fake by IP, so the `Host` header cannot be checked there.
- **Not recorded:** a data response (listing or about) from today. See below.

## Why no data response was recorded from today

Reddit's edge returns `403` with the page "You've been blocked by network security" to data requests from the development network. That included Redlib's own authenticated request (its token, its browser emulation, `oauth.reddit.com`) as well as plain `curl`, on 2026-11-29. The token exchange above succeeded from the same network in the same minutes. I do not know why the edge blocks this connection, and I have not tried another network. Recording today's data responses needs a network Reddit accepts, and `cargo test-live-reddit` is the profile for live runs.

## Sanitising

No credentials or personal data are in these files. PRAW had already replaced tokens in its recordings. This repository also replaces the strings listed above, because they carry other people's usernames and post text, and the live-observed token and session values.
