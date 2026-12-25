# Shields filter syntax

In a regular window, open **Elaris Shields → Block an element…** and click
the highlighted item. Use **Larger** to select its container or **Smaller**
to step back. **Block** saves a site rule; Escape cancels without saving.
This hides matching elements, not the network requests that load them.

To undo a block, open **Elaris Shields → Restore hidden elements…** on
the same host. The latest rule appears first. Select a rule and choose
**Restore**. This removes that custom selector, not any matching rules
from subscriptions or other hosts.

Elaris checks one Adblock rule per line against `adblock` 0.13.5 and the
features used by Ladybird `839165a3e`. A successful parse alone is not enough:
for example, this version parses `$to` but discards those rules when building
the matcher. This is not full uBlock Origin or AdGuard compatibility.

| Feature | Examples and limits |
| --- | --- |
| Network blocking and exceptions | `\|\|ads.example^`, `@@\|\|ads.example/allowed.js$script`, wildcards, separators and Rust regex patterns. Regex compilation is lazy; validation does not guarantee a regex compiles or matches. |
| Request constraints | Types such as `image`, `script`, `xhr` and `subdocument`; `third-party`/`3p`, `1p`, `domain=`/`from=` with `\|`-separated source hosts and `~` exclusions; `method=GET\|POST` (GET, HEAD and POST only). Also `important`, `badfilter` and the parser's regex-only `match-case`. |
| Query cleanup | `\|\|news.example^$removeparam=utm_source` removes a named parameter. No regex, blanket removal or exceptions. A query rewrite needs a request path where Ladybird permits replacements. |
| Content Security Policy | `\|\|news.example^$csp=script-src 'none'`, `@@\|\|news.example^$csp`. Only navigation responses for documents and subdocuments. Reporting directives are excluded. |
| Local replacements | `redirect=`, `redirect-rule=` and `rewrite=` accept only the registered resources below. `redirect-rule` alone does not block. Ladybird uses local data responses only on blocked GET/HEAD requests where replacements are enabled, not worker script loads. |
| Element hiding | `##.sponsor`, `news.example##div:has(> .sponsor)`, `news.example#@#.sponsor`, `@@\|\|news.example^$generichide`. Generic class/ID hiding, host-scoped selectors, selector lists, exceptions and native CSS pseudo-classes. Matching ultimately depends on Ladybird's CSS implementation. |
| Styling | `news.example##.banner:style(visibility: hidden !important)`; simple declarations only, no functions, URLs, escapes or at-rules. |

Ladybird registers `noop.js` (`noopjs`, `abp-resource:blank-js`), `noop.txt`
(`nooptext`), `noop.html` (`noopframe`), `noop.css`, `empty`, and `1x1.gif`
(`1x1-transparent.gif`). A numeric `:priority` suffix is allowed. No other
replacement names, arbitrary redirect URLs, scriptlets, HTML filtering, DOM
actions such as `:remove()`, procedural operators such as `:has-text()`,
dynamic filtering, hosts-file mappings, `$tag` or `$to` are supported.
The builds do not enable the optional CSS validator. The syntax check excludes
non-CSS actions and unsafe stylesheet boundaries, not every invalid selector
or unknown property.

## Input handling

- `settings::validate_content_blocker_rules` reports the first invalid line
  using one-based physical line numbers, including intervening comments.
  Empty or comment-only drafts are valid so users can clear their rules.
- Bare alphanumeric rules need at least three characters. A rule like `sd`
  would block any URL containing those letters, including YouTube's
  `webcomponents-sd.js`. Shields skips such lines in saved custom rules
  without deleting them. To target one site, use `sd$domain=example.org`.
- `shields::prepare_list` returns only supported rules, in order, each ending
  in LF. It drops blank lines, `!` and `# ` comments, and Adblock/uBlock
  headers without counting them. It accepts a UTF-8 BOM and CRLF.
- Unsupported lines are omitted **whole**, never retried without options.
  `skipped` counts omitted lines including `!#` directives, both arms of
  conditional groups and continued lines. No includes are fetched and no
  environment conditions are guessed. Manual rules reject directives.
- The caller must decode UTF-8. External lists over 64 MiB, binary NULs,
  apparent HTML or JSON responses, unbalanced conditionals, and lists without
  usable filters return an error rather than replacing a working list. A rule
  is limited to 64 KiB. A payload of only bare alphanumeric words is not
  considered a downloaded filter list.

## Engine references

At the pinned revision, see `Libraries/LibFetch/Rust/src/content_blocker.rs`
(`cosmetic_css_for_url`, `redirect_resources`, `rust_content_blocker_check`),
`Libraries/LibFetch/Fetch/Fetching/Fetching.cpp` (`apply_content_blocker_policies`,
`remove_blocked_query_parameters`, `content_blocker_response`), and
`Libraries/LibWeb/DOM/Document.cpp` (`content_blocker_style_sheet`).
`Tests/LibFetch/TestContentBlocker.cpp` exercises the native integration.

## Offline matcher benchmark

From the repository root:

```sh
cargo test --locked --release -p elaris-core --lib --jobs 4 shields::benchmark::matcher -- --exact --ignored --nocapture --test-threads=1
```

`crates/elaris-core/src/shields/benchmark.rs` generates 10,000 synthetic
hosts, each with a third-party block, a script exception and a cosmetic rule.
Every tenth host also gets two intentionally unsupported rules. The test
asserts the audit counts, warms the engine with 6,144 labeled requests, then
checks all decisions in 16 measured passes. Cases cover scripts, images,
exceptions, a nonmatching type, same-party traffic and unrelated hosts.

Latency measures `Engine::check_network_request` with `Request::preparsed`,
including the clock overhead, not URL parsing, public suffix lookup, IPC,
CSS rendering, downloads or page load. Peak RSS is `getrusage` for the
isolated test process, including the corpus, engine construction and samples,
not an incremental browser memory cost. Coverage describes only this fixture,
not live sites or third-party lists.

One release run on an Apple M5, macOS 27.3, rustc 1.98.0:

| Measurement | Result |
| --- | ---: |
| Source | 1,198,377 bytes |
| Accepted / skipped | 30,000 / 2,000 (93.75% accepted) |
| Audit / engine build | 23.75 ms / 50.51 ms |
| Correct decisions | 98,304 / 98,304 (32,768 blocked, 65,536 allowed) |
| Matcher p50 / p95 / p99 | 291 / 625 / 875 ns |
| Peak RSS | 15,843,328 bytes |

## Publisher snapshot check

Save the raw UTF-8 files from the URLs in `src/shields/manager.rs`. The test
itself makes no network requests. It checks four ad/tracker scripts and four
negative controls with the same source host and request types on each run.
Use one process per selection for peak RSS:

```sh
export SHIELDS_LISTS=easylist.txt:easyprivacy.txt
cargo test --locked -p elaris-core --lib shields::benchmark::publisher_lists -- --exact --ignored --nocapture
export SHIELDS_LISTS="$SHIELDS_LISTS:fanboy-social.txt:17.txt"
cargo test --locked -p elaris-core --lib shields::benchmark::publisher_lists -- --exact --ignored --nocapture
```

On 2026-12-24 the two selections prepared 139,019 and 155,503 rules
respectively. Both blocked the four scripts and allowed all four controls.
Peak RSS in the two isolated macOS test processes was 45,858,816 bytes
(Standard) and 46,104,576 bytes (Aggressive). These are not browser totals.
Publishers change their lists: archive your inputs when comparing revisions.
The SHA-256 digests of the inputs above, in order, were:

```text
bd4e07b8ed6905c95094242e77e9614302f2b4391829da57df5282f866f18f50  easylist.txt
fff3c0de6f353245ca5be9b6c7f88a6fcd9e774e0486e4bc66b2422eb64182ed  easyprivacy.txt
c9812c99119dd895a82a9825c5833b53feb613a9d79c75c54243b0b795d3e19d  fanboy-social.txt
f7c78d602453ccee56da19bc988c27de6f1255e3bff46e1edc413a0cc4313179  17.txt
```
