# Content blocking

Open **Settings → Privacy & security → Content blocking** to toggle the blocker and its built-in lists, add a
subscription by HTTP(S) URL, import a local filter list, or manage your own rules. Custom
subscriptions and imported lists are stored in the browser profile. Elaris stores your
manual rules in `config.toml` under `[content_blocking].custom_filters`.

The manual editor accepts one rule per line. It validates the full draft with adblock-rust
before saving. If any non-comment line is invalid or unsupported, Elaris shows the
line and parser error and keeps the saved rules and active filters unchanged. Delete a line from
the editor to remove that rule; use **Remove** beside a custom list to remove that list.

## Windows

Elaris uses adblock-rust to filter WebView2 subresource requests and frame navigations.
EasyList and EasyPrivacy are on by default. The first navigation waits for the initial
list download and compilation. Elaris caches lists in the profile, checks for updates
daily and keeps the previous copy if an update fails. A new profile needs a successful
download before it can apply a remote list.

Reload a page after changing the rules. Elaris applies standard CSS hiding rules to
the top-level document at DOM ready. Generic selectors are matched against the first
4,096 distinct class and ID names collected then. Elements added later with new names
can escape those selectors. Procedural actions and scriptlet injection are unsupported.

## Rule syntax

The bundled engine uses the Rust `adblock` parser. It supports standard Adblock Plus style network
patterns and exceptions, including domain anchors such as `||ads.example^`, exception patterns
such as `@@||ads.example/allowed^`, and parsed request-type and domain options. It also parses
cosmetic hide rules and exceptions that use `##` and `#@#`, with a subset of cosmetic actions and
procedural selectors supported by that parser.

This is not full uBlock Origin compatibility. Scriptlet injection, dynamic filtering, HTML
filtering, arbitrary uBlock directives, and other syntax the bundled parser rejects are not
supported.
Hosts-file lists are not parsed as Adblock lists. Downloaded subscriptions can contain lines the
engine skips; a local import is checked before it is added and reports the first invalid or
unsupported line.
