# Profiles, Spaces and Containers: implementation plan

Status: steps 0 and 1 are done and green on macOS and Linux x86_64 CI at `8770f36a4` (see the closing assessment in [browsing-contexts.md](browsing-contexts.md)). Step 2 is next. Production admission stays closed until every gate in the last section passes. Evidence and limits for what exists today are in [browsing-contexts.md](browsing-contexts.md).

## Starting point

What Stage 4 leaves in place, so this plan builds on it and does not redo it:

| Piece | State |
| --- | --- |
| Profile registry, leases, deletion fence, `Identity-<container>` native roots | Done and tested. Default profile keeps the legacy layout. |
| Profile-owned services (storage, settings, permissions, downloads, bookmarks, Passport, window sessions) | Done. No process-global profile state. |
| Engine boundary | Every command is authorised (`Owner`, scope, application handle). A tab binds once. Download updates and actions stay with their context. |
| Native sessions | The runtime opens one per `ContextKey`, on demand, holds the profile lease and retires idle ones. The session calls are in the shipped library behind an admission switch that is off in every shipped build, so only the probe library opens one. |
| Session restore | Records profile and container, refuses any other identity whole, preserves the file. No Space identity. |
| Measured cost | An active extra session adds about three processes and 140 MiB RSS. A dormant one adds no processes. Retiring returns the tree to its prior size. |

## Scope and non-goals

In scope: user-visible profiles, per-profile containers, and Spaces as tab organisation. Out of scope: syncing, sharing data between profiles, a process per Space, extensions per profile, enterprise policy, and anything that would let a Space or container loosen a profile's security setting.

Rules carried over from the admission contract: a Space selects a container and owns layout and appearance only. A container may only tighten what its profile allows. A private window never persists anything, whatever its profile prefers.

## Order of work

Each step ships behind the closed gate and has its own tests. Do not start a step until the one before it is green on macOS and Linux x86_64 CI.

### 0. Clear what blocks everything (done)

- Linux x86_64 bridge job green. It has crashed in `native_session_leases` (SIGSEGV) on several commits, before the two-profile tests run. Fix the cause first.
- Tag `PermissionSaved` and `ContentBlockerRulesRejected` with their origin context, as downloads are, and audit that neither can reach another profile's window.
- Bound the download updates held for windows that never poll.

### 1. A production bridge that can open a second session, closed by default (done)

Move `open_context`, `persistent_view`, `close_context` and the per-session commands out of the probe library into the runtime bridge, behind one admission switch that production leaves off and that no preference or environment variable can turn on. Keep the export check (`elaris_ladybird_admission`) and extend it to assert the switch is off. Re-run the native two-profile suite with the switch on in test builds only.

Done when: tests pass with the switch on, the shipped binary's exports show it off, and the probe library is no longer needed for ordinary behaviour tests.

### 2. Profile management

- Split configuration into application and profile settings. Application owns platform preferences. Profile owns history, downloads and security defaults.
- Create, rename and delete (registry already supports them). Deletion goes through the lease fence and the runtime's retirement.
- A window belongs to one profile for life. A profile switcher opens a window of that profile. Nothing moves a tab between profiles (already enforced).
- Download start path per session, so Retry and Save Link As work outside the default profile (done: they start in the originating window's session).
- Task Manager shows each process's contexts (already carried, not displayed).

Done when: two profiles run side by side with separate history, settings, downloads, bookmarks and website storage, survive a restart, and delete cleanly while another profile is live.

### 3. Containers

- A container registry per profile, with immutable numeric IDs, names and an icon token. Container 1 is the default. Allocation is transactional like profiles.
- A tab opens in a container. A new tab inherits its opener's. Popups already adopt only within their owner.
- One native session per (profile, container). Roots are the existing `Identity-<container>` directories.
- Restore already records the container. Add the UI that shows which container a tab is in.

Done when: the same site in two containers has separate cookies, storage and cache, and restore returns each tab to its container with storage intact.

### 4. Spaces

- A Space owns tab organisation and appearance and selects one container. It owns no engine state and costs no process.
- Persist the Space in the session format (new version, old versions read as Space 1) and refuse a session that names a Space it does not have, whole and preserved, like any other identity.
- Switching Space changes which container's tabs are shown. It never changes a tab's container.

Done when: Space persistence round-trips, a deleted Space's session is refused and kept, and switching Spaces opens no new native session by itself.

### 5. Lifecycle and budgets

- Retire idle sessions on a timer, not only at command boundaries, and reopen on demand.
- A budget for live sessions per machine, with a clear message when it is reached. Use the benchmark harness for the numbers: dormant sessions should stay free, active ones near 140 MiB each.
- Interrupted creation, deletion and session writes recover on restart (already tested for profiles, extend to containers and Spaces).

### 6. Disclosure and hardening

- Passkeys and system credential stores are shared by every profile, container and private window. Show this where a user would expect isolation. Do not describe it as isolation anywhere.
- Filter lists and their management are application-wide. Enforcement is per session. Say so in settings.
- DNS, proxy and TLS client certificates have no per-session support upstream. Document, do not fake.
- Re-run the Ladybird patch compatibility check at the pinned revision and for any pin change.

## Test plan

Every isolation claim needs a positive same-context control beside its negative cross-context probe.

| Area | Tests |
| --- | --- |
| Storage | Cookies, Web Storage, IndexedDB, OPFS, HTTP cache, permissions, downloads: independent across profiles and across containers, survive restart, clear independently. |
| Lifecycle | Retire, reopen, delete under load, interrupted creation and deletion, stale callbacks after retirement. |
| Restore | Each profile, container and Space restores its own tabs. Unknown, deleted and foreign identities are refused whole and preserved. Legacy sessions restore as defaults. Private never persists. |
| Authority | Every new command has a scope. Tabs bind once. No window of one profile can act on another's views, downloads or processes. |
| Platform | All of the above on macOS and Linux x86_64 in CI, plus fmt, clippy and the full test suite. |
| Performance | Dormant, active and many-container runs with the benchmark harness on both platforms. |

## Admission gate

Production admission opens only when all of these hold, recorded in the admission matrix:

1. Linux x86_64 and macOS bridge jobs green on the commit that flips the switch.
2. The native two-profile and container suites pass with the switch on, and the shipped binary shows it off until the flip.
3. No open item in the "Blockers before Profiles can be admitted" table except those explicitly accepted in writing.
4. A security review of the commits since Stage 4, against the commits themselves.
5. Benchmarks recorded on both platforms.
6. The disclosure text in step 6 shipped and reviewed.

## Open questions

- Whether a container may live under more than one Space, or exactly one (this plan assumes a Space selects one container, containers can serve several Spaces).
- Whether deleting a profile with a live private generation waits or is refused.
- The limit on live sessions per machine, to be set from the Linux benchmark.
