# Automatic update publication

Elaris uses GitHub Releases for immutable application artifacts and GitHub Pages for small,
cryptographically signed update metadata. Only tagged beta and stable builds use production feeds.

## Distribution and channel policy

| Installation | Metadata URL | Artifact source |
| --- | --- | --- |
| macOS Apple Silicon beta | `https://obliqueco.github.io/elaris/updates/macos/arm64/beta/appcast.xml` | Versioned GitHub Release DMG |
| macOS Apple Silicon stable | `https://obliqueco.github.io/elaris/updates/macos/arm64/stable/appcast.xml` | Versioned GitHub Release DMG |
| Linux x86_64 beta/stable | `https://obliqueco.github.io/elaris/updates/linux/{beta,stable}/x86_64/` | Versioned GitHub Release AppImage |
| Linux ARM64 beta/stable | `https://obliqueco.github.io/elaris/updates/linux/{beta,stable}/aarch64/` | Versioned GitHub Release AppImage |

Private alpha builds do not embed production update configuration, run automatic update
checks, display nonfunctional update actions, or publish metadata. Existing local preview and
signed fixture feeds remain available for development. Public beta builds check only beta
metadata, which may offer newer beta releases and stable releases. Stable builds use only the
stable feed. Bare `v0.x.y` tags go to beta. They may be GitHub prereleases or normal
releases with the word “Beta” in the title or first line of the release notes.
Explicit `-beta.N` tags must be GitHub prereleases. Bare `v1.0.0` and later tags are stable. No installed alpha is migrated to beta,
and stable clients do not receive beta.

Linux TUF metadata authenticates target names, semantic versions, channels, architecture,
lengths, hashes, and role versions. The signed target name maps to an exact URL of the form
`https://github.com/obliqueco/elaris/releases/download/vVERSION/ASSET`. The client does
not use GitHub's mutable `latest` URL or the release API for trust. It follows only the HTTPS
redirect to `release-assets.githubusercontent.com`. Sparkle verifies the signed appcast,
Ed25519 artifact signature, Developer ID identity, and notarized DMG. The publisher derives the
signing key's public half and requires it to match the selected appcast's configured public key;
it separately validates the DMG's embedded channel key and feed. GitHub Release API digests are
an additional publication check, not the clients' trust root.

The metadata workflow stages a complete Pages tree, commits it to the dedicated
`update-metadata` branch, then deploys that snapshot through GitHub Pages Actions. TUF
versioned metadata and prior roots are retained; only the small metadata tree is hosted on
Pages. A single workflow concurrency group serializes release and refresh publications. A
failed build or validation does not deploy; a failed Pages deployment leaves the previous
deployed site available. Configure repository Pages to use **GitHub Actions** and initialize
the metadata branch before enabling production updates.

## Public downloads website

The [landing repository](https://github.com/obliqueco/landing) builds its downloads page
from the public, immutable GitHub Releases catalogue. It links directly to versioned assets;
the website does not store installers or decide what an installed application trusts. The
signed updater feeds above are independent of the website.

For a prompt rebuild after publication, set a fine-grained token scoped to the landing
repository (Contents: write) as the secret `LANDING_DISPATCH_TOKEN` of the browser's
`landing-dispatch` environment. Limit that environment's deployment branches and tags to `v*`.
Set `DEPLOY_HOOK_URL` in the landing repository to its hosting provider's deploy hook.
The browser workflow verifies that a published beta or stable release is immutable before
sending `release-published` to the landing workflow. If no dispatch token is configured,
use the landing repository's manual rebuild or daily schedule; neither configuration
publishes an alpha build or enables signed updates.

## Merge and activation gates

The updater and publication tooling can be merged while public updates are disabled. Merging
requires passing CI, the disposable-key publication suite, code review, and the normal PR
checks; it does not require production keys, GitHub Pages setup, or release publication.

Public beta activation is a separate owner decision. Before enabling it, validate the exact
signed/notarized DMG and real Type 2 AppImage install/relaunch flows on native x86_64 and ARM64
Linux; generate and back up production Sparkle and TUF keys; configure protected signing
environments and public trust roots; initialize and protect the `update-metadata` branch;
enable immutable GitHub Releases and Pages; confirm all official architecture artifacts are
available; then set `ELARIS_ENABLE_PUBLIC_UPDATES=approved`. This enables future beta/stable
builds and publication workflows; it does not migrate alpha installations or publish an
existing release.

## Owner setup before public beta

Do not run key-generation commands until the release owner approves production setup. Keep
root and Sparkle private keys in encrypted offline backups. No production private keys should
be placed in source, build variables, release assets, or chat.

### 1. Configure GitHub Pages and release policy

In repository settings:

1. Enable immutable releases so published release assets cannot be replaced.
2. Set Pages **Build and deployment** source to **GitHub Actions**.
3. Create an empty `update-metadata` branch containing `.nojekyll` and `updates/`. Protect it
   against deletion and force pushes; allow the repository's Actions token to push normal
   metadata commits. Do not require human review for the scheduled refresh environment.
4. Create protected GitHub environments listed below. Allow publication runs only from
   `main` and version tags (`v*`) that resolve to `main` history. Require an owner review for
   `update-publication-linux-*` and `update-publication-macos`; let `update-refresh-linux-*`
   run without reviewer approval so expiring TUF timestamps can refresh on schedule. The
   refresh environments hold only the snapshot and timestamp keys.

Create the initial metadata branch from a local clone:

```sh
git switch --orphan update-metadata
git rm -rf .
mkdir -p updates
touch .nojekyll
git add .nojekyll updates
git commit -m "chore(updates): initialize Pages metadata site"
git push origin update-metadata
git switch main
```

### 2. Generate Sparkle keys

On a trusted Mac with the pinned Sparkle SDK, generate separate beta and stable keys. These
commands generate private keys, so only run them after approval and back up the exports.

```sh
work=$(mktemp -d "${TMPDIR:-/tmp}/elaris-sparkle-keys.XXXXXX")
python3 packaging/macos/sparkle.py fetch "$work/sdk"
for channel in beta stable; do
  "$work/sdk/bin/generate_keys" --account "elaris-$channel"
  "$work/sdk/bin/generate_keys" --account "elaris-$channel" -p
  umask 077
  "$work/sdk/bin/generate_keys" --account "elaris-$channel" -x "$work/$channel-private-key"
done
```

Store the printed public values as repository variables:

- `ELARIS_SPARKLE_BETA_PUBLIC_KEY`
- `ELARIS_SPARKLE_STABLE_PUBLIC_KEY`

Use `gh secret set` from a trusted terminal for the protected environment secrets:

```sh
gh secret set ELARIS_SPARKLE_BETA_PRIVATE_KEY --env update-publication-macos < "$work/beta-private-key"
gh secret set ELARIS_SPARKLE_STABLE_PRIVATE_KEY --env update-publication-macos < "$work/stable-private-key"
```

Keep the beta/stable public keys available to the trusted builds. The private keys only sign
appcasts after a published release; they are not needed in an alpha build or pull request.

### 3. Generate Linux TUF repositories

Create separate roots and online role keys for each architecture and channel. Keep each
`root.pem` offline; the JSON root is public. The role private keys are protected environment
secrets used to sign target, snapshot, and timestamp metadata.

```sh
work=$(mktemp -d "${TMPDIR:-/tmp}/elaris-tuf-keys.XXXXXX")
python3 -m venv "$work/venv"
"$work/venv/bin/pip" install --require-hashes -r packaging/requirements-publication.txt
for arch in x86_64 aarch64; do
  for channel in beta stable; do
    "$work/venv/bin/python" packaging/linux/init-tuf-root.py "$work/$arch-$channel"
    chmod -R go-rwx "$work/$arch-$channel"
  done
done
```

Set the public roots as repository variables. Load the three online signing keys into the
publication environments and only the snapshot and timestamp keys into the refresh
environments. This loop handles all four architecture/channel repositories after the
environments have been created:

- `ELARIS_TUF_X86_64_BETA_ROOT`
- `ELARIS_TUF_X86_64_STABLE_ROOT`
- `ELARIS_TUF_AARCH64_BETA_ROOT`
- `ELARIS_TUF_AARCH64_STABLE_ROOT`

For each architecture, create two environments: `update-publication-linux-x86_64` and
`update-refresh-linux-x86_64`, then the equivalent `aarch64` environments. In each
architecture's environments, use these channel-specific secret names:

- `ELARIS_TUF_BETA_TARGETS_PEM`, `ELARIS_TUF_BETA_SNAPSHOT_PEM`,
  `ELARIS_TUF_BETA_TIMESTAMP_PEM`
- `ELARIS_TUF_STABLE_TARGETS_PEM`, `ELARIS_TUF_STABLE_SNAPSHOT_PEM`,
  `ELARIS_TUF_STABLE_TIMESTAMP_PEM`

Run this from the trusted clone and key directory. The private keys are read from files and
sent directly on standard input to GitHub CLI:

```sh
for arch in x86_64 aarch64; do
  arch_upper=$(printf '%s' "$arch" | tr '[:lower:]' '[:upper:]')
  for channel in beta stable; do
    channel_upper=$(printf '%s' "$channel" | tr '[:lower:]' '[:upper:]')
    key_dir="$work/$arch-$channel"
    gh variable set "ELARIS_TUF_${arch_upper}_${channel_upper}_ROOT" \
      --body "$(cat "$key_dir/root.json")"
    gh secret set "ELARIS_TUF_${channel_upper}_TARGETS_PEM" --env "update-publication-linux-$arch" \
      < "$key_dir/targets.pem"
    for environment in "update-publication-linux-$arch" "update-refresh-linux-$arch"; do
      gh secret set "ELARIS_TUF_${channel_upper}_SNAPSHOT_PEM" --env "$environment" < "$key_dir/snapshot.pem"
      gh secret set "ELARIS_TUF_${channel_upper}_TIMESTAMP_PEM" --env "$environment" < "$key_dir/timestamp.pem"
    done
  done
done
```

Repeat for stable and ARM64, then copy the snapshot and timestamp secrets to the matching
refresh environment. Set each of the four public root variables in the repository. Root rotation must
publish sequentially versioned roots; retain every previously published root in the Pages
tree. Rotate online role keys through a root metadata update. Keep a tested offline recovery
copy of the root keys and document the new public root before releasing it.

### 4. Enable publication explicitly

Set the single repository variable below only after the protected environments, public roots,
keys, Pages branch, immutable release policy, and exact platform artifacts are ready:

```sh
gh variable set ELARIS_ENABLE_PUBLIC_UPDATES --body approved
```

This opt-in enables signed metadata configuration in future beta/stable builds and permits
publication workflows. Tagged beta/stable release builds fail closed unless it is set, so a
public build cannot ship with nonfunctional update controls. It does not publish an existing alpha release or migrate alpha installations.

## Release and expiry behavior

The normal release workflow continues to create a draft release after builds pass. After an
owner publishes that release, `release.published` triggers the update workflow. It accepts
only valid beta or stable tags and requires the GitHub Release to be public, immutable, and to
contain the exact versioned artifact with the expected digest and size. Alpha, canary, draft,
missing-asset, and incomplete-architecture releases are never advertised.

For beta, metadata advances only the beta feeds. Stable updates advance both stable feeds and the Linux beta feed. Sparkle signs the appcast matching the DMG channel. The workflows publish the Pages
tree only after both Linux architecture jobs and the macOS validation have succeeded.

The scheduled workflow refreshes Linux timestamp/snapshot metadata every eight hours without
building Elaris or Ladybird or changing target identities. It keeps the signed targets role
byte for byte and never receives the targets key. It is disabled unless the explicit
opt-in is set. Expiration remains bounded by TUF metadata; monitor the scheduled Actions runs
and keep the refresh role keys available. If refresh fails, existing metadata stays deployed
but eventually expires and clients fail closed.

Targets metadata is valid for 180 days from each publication. Refresh runs warn when less
than 30 days remain. Renew it with a manual workflow run with a blank tag, which uses the
reviewed publication environments and the targets key. Metadata published before this change
expires 30 days after its last refresh, so run one manual renewal before removing the targets
keys from the refresh environments.

## Linux package repositories

GitHub hosts the APT and DNF feeds. GitHub Releases stores the installers, signed
`InRelease`, `Packages.gz`, public key and signed RPM metadata archive. Pages stores only
the public key, a small [APT mirror list](https://manpages.debian.org/stable/apt/apt-transport-mirror.1.en.html)
and DNF metadata. RPM download URLs point directly to the versioned release. No AWS
account, additional site or scheduled key access is required.

The [release workflow](../.github/workflows/release.yml) waits for the
`package-publication` reviewer on version tags. It validates the original checksums,
signs the RPMs, regenerates their checksums and signs both indexes before creating the
draft. Review the tag and workflow source before approving. The environment is limited
to `v*` tags and holds the armored `ELARIS_PACKAGE_GPG_PRIVATE_KEY` secret. The public
fingerprint is pinned by the repository variable `ELARIS_PACKAGE_GPG_FINGERPRINT`.
Back up the private key securely offline; the GitHub secret cannot be read back.

Publishing an immutable public release verifies the signed metadata against that key
and updates the existing Pages snapshot alongside TUF and Sparkle. The beta feed also
receives stable releases; stable never receives beta. Alpha and canary do not change
either feed. A failed publication can be retried from the original release event.
To recover after a workflow fix, run **Publish signed update metadata** on `main`
with `release_tag` set to the exact current GitHub Latest tag (for example `v0.1.0`).
This verifies the existing immutable release and signs its feeds without rebuilding it.
Leave the input blank for the Linux metadata refresh only.

After a public release, the workflow compares the live Sparkle appcast, both Linux
timestamps, APT mirror list and DNF index with the signed Pages snapshot. It allows
one cache lifetime for propagation, then redeploys the same artifact once if needed.
If the feeds still differ after another cache lifetime, the workflow fails.
The first feed becomes available only on publication, not when a draft is created.

### Enroll a machine

Use `beta` for the public beta or `stable` after the first stable release. Verify the
public key before installing it. Standalone installers do not silently add repositories.

```sh
channel=beta
base=https://obliqueco.github.io/elaris/updates/packages
curl -fsS "$base/elaris.asc" -o elaris.asc
gpg --show-keys --fingerprint elaris.asc
```

Expected fingerprint: `55B9 0CE5 A5F9 71B9 285B  A0BF CB7C FF9D EF28 99A2`.
Stop on any mismatch.

Ubuntu 24.04:

```sh
sudo install -Dm644 elaris.asc /etc/apt/keyrings/elaris.asc
echo "deb [signed-by=/etc/apt/keyrings/elaris.asc] mirror+$base/$channel/apt.txt ./" | sudo tee /etc/apt/sources.list.d/elaris.list
sudo apt update && sudo apt install elaris
```

Fedora 44:

```sh
sudo install -Dm644 elaris.asc /etc/pki/rpm-gpg/elaris.asc
sudo tee /etc/yum.repos.d/elaris.repo <<EOF
[elaris]
name=Elaris
baseurl=$base/$channel/
enabled=1
gpgcheck=1
repo_gpgcheck=1
gpgkey=file:///etc/pki/rpm-gpg/elaris.asc
EOF
sudo dnf install elaris
```

APT and DNF control upgrade scheduling. The in-app TUF updater stays AppImage-only.
Flatpak distribution is deferred pending a [Flathub submission](https://docs.flathub.org/docs/for-app-authors/submission).

## Local validation

The disposable test suite generates local test keys and verifies publication, semver channel
eligibility, root rotation, refreshes, corruption rejection, architecture mismatch, stale
generations, and concurrent publisher rejection. It never contacts production Pages or uses
production keys.

```sh
work=$(mktemp -d "${TMPDIR:-/tmp}/elaris-publication-test.XXXXXX")
python3 -m venv "$work/venv"
"$work/venv/bin/pip" install --require-hashes -r packaging/requirements-publication.txt
"$work/venv/bin/python" packaging/linux/test-publication.py
```

The Sparkle fixture remains isolated from production. Before enabling publication, validate
the exact signed and notarized DMG with the fixture and publication verifier, then run an
isolated Sparkle install/relaunch. Linux needs genuine Type 2 AppImage FUSE replacement and
relaunch validation on native x86_64 and ARM64 hardware. Keep publication disabled until those
checks pass.

For emergency recovery, stop publication by unsetting `ELARIS_ENABLE_PUBLIC_UPDATES`; clients
fail closed on invalid or expired metadata. Never roll metadata back or delete historical
roots to recover. Restore the last known valid Pages snapshot or publish a newer signed
generation with corrected metadata. If a signing key is compromised, use the TUF root role to
rotate or revoke the affected role; if the root itself is compromised, distribute a new
trusted application build through the official manual download process.
