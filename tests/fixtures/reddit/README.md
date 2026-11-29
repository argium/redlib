# Reddit response fixtures

These files feed the fake Reddit in `src/fake_reddit.rs`. They are **shaped by a published contract, not captured from live traffic**, and every value (ids, names, titles, counts) is invented.

## Contract

- **Source:** [reddit-archive/reddit](https://github.com/reddit-archive/reddit), `r2/r2/lib/jsontemplates.py` at commit `a57450aec3` (2016-09-22).
  - A listing is `{"kind": "Listing", "data": {"after", "before", "children", "modhash"}}` (`ListingJsonTemplate`).
  - A post is a `t3` thing whose `data` has a boolean `over_18` (`LinkJsonTemplate`). The post fields come from the same template.
  - A community is a `t5` thing whose `data` has the key `over18` (`SubredditJsonTemplate`: `over18="over_18"`).
- **Request and reply headers:** the OAuth API is served from `oauth.reddit.com` and requires a bearer token; it returns `X-Ratelimit-Used`, `X-Ratelimit-Remaining` and `X-Ratelimit-Reset` (Reddit API rules and the archived API wiki).

## Limits

- The source is archived code from 2016. Reddit's live API may have added or changed fields since. The fixtures keep only the fields Redlib reads, plus the others the template defines, so a test can show how Redlib handles this shape. It does **not** show that today's Reddit sends exactly this.
- No live request was made to build these files: Reddit refuses requests from the development network.
- Fixtures contain no credentials or personal data.

## Files

| File | Reply to | Used by |
| --- | --- | --- |
| `listing_all_hot.json` | `GET /r/all/hot.json?&raw_json=1` | the SFW-only listing test |
| `about_nsfw_community.json` | `GET /r/fixture_sub/about.json?raw_json=1` | the SFW-only RSS test |
