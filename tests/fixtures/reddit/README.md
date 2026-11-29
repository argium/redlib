# Reddit response fixtures

These files feed the fake Reddit in `src/fake_reddit.rs`. They are **recordings of real Reddit API responses** with the identifying and content-bearing strings replaced. Everything else (field names, types, flags, counts, timestamps, nesting) is as Reddit sent it.

## Where each response comes from

The recordings are from [praw-dev/praw](https://github.com/praw-dev/praw) (BSD 2-Clause), `tests/integration/cassettes/`, at commit `2d2320d` (2026-11-26). PRAW is Reddit's most widely used API client library, and its integration tests record real exchanges with `oauth.reddit.com` (request, status, headers and body).

| Fixture | Recorded response | Recorded | Replaces |
| --- | --- | --- | --- |
| `listing_best_two_posts.json` | `GET /best?limit=100&raw_json=1`, status 200, in `TestFront.test_best.json`. Two of the 100 posts: `8h829z` (`over_18: false`) and `8h8pwt` (`over_18: true`). The listing envelope (`kind`, `modhash`, `dist`, `after`, `before`) is as recorded; `dist` is set to 2. | 2018-05-05 | post `title`, `author`, `permalink`, `url`, flair fields |
| `about_nsfw_community.json` | The `t5` thing `madaidan` with `over18: true`, from `GET /subreddits/premium/?limit=100&raw_json=1` in `TestSubreddits.test_premium__with_premium.json`. | 2020-06-27 | `display_name`, `url`, `title`, description and image fields |

The fake also sends the response headers recorded with that 2020 listing: `server: snooserv`, `content-type: application/json; charset=UTF-8`, `x-ratelimit-remaining: 423.0`, `x-ratelimit-reset: 411` and `x-ratelimit-used: 177`.

## What these show, and what they do not

- A real Reddit listing is `{"kind": "Listing", "data": {...}}` whose `children` are `t3` things with a boolean `over_18`. A real community is a `t5` thing with `over18` (no underscore). Redlib reads both spellings, and the tests exercise both.
- **The listing was recorded for `/best`, and the fake serves it for `/r/all/hot.json`.** Reddit returns the same listing shape for those paths, but the recording is not of that exact request. The route a test serves is the route Redlib asks for.
- **The community was recorded inside a listing, and the fake serves it as the reply to `/r/<name>/about.json`.** An `about` reply is the same `{"kind": "t5", "data": {...}}` thing. A real 2023 `about` reply (`TestSubreddit.test_submit_image.json`) has 17 more fields than the listing item (for example `allow_chat_post_creation`, `coins`, `should_archive_posts`). Redlib does not read them.
- **The recordings are from 2018 and 2020.** Reddit's API may have changed since. A passing test shows how Redlib handles these responses, not that today's Reddit sends exactly this.
- **Not recorded here:** an NSFW listing from today, or any response from a mobile-spoof client. The cassettes were recorded by PRAW with its own headers, not Redlib's.

## Why these were not recorded live

Reddit's edge returns `403` with the page "You've been blocked by network security" to every data request from the development network, including Redlib's own authenticated requests using its browser emulation. Redlib's token exchange does work from the same network. The block is a property of that network's reputation, not of Redlib. Live recording therefore has to be done from a network Reddit accepts, and `cargo test-live-reddit` is the profile for that.

## Sanitising

No credentials or personal data are in these files. The recordings were already scrubbed of tokens by PRAW. This repository also replaces the strings listed above, because they carry other people's usernames and post text.
