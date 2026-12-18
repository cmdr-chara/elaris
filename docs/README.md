# Elaris documentation

| I want to… | Start here |
| --- | --- |
| Install a build | [Install Elaris](install.md) |
| Change settings or shortcuts | [Configuration](configuration.md) |
| Add filters or check supported rule syntax | [Content blocking](content-blocking.md) |
| Build or run from source | [Development setup](../SETUP.md) |
| Contribute a change | [Contributing](../CONTRIBUTING.md) |
| Review project policies | [Code of conduct](../.github/CODE_OF_CONDUCT.md), [trademarks](TRADEMARKS.md) |
| Build or test the native engine | [Ladybird bridge](../bridge/README.md) |
| Package or publish a release | [Release procedure](release.md), [macOS signing](macos-signing.md), [update publication setup](update-publication.md) |
| Check public beta gates | [Public beta readiness](public-beta-readiness.md) |

## How Elaris works

- [Architecture](architecture.md): code map, browser threads, and local storage.
- [UI design and checks](ui-design.md): layout, controls, and graphical verification.
- [Accessibility](accessibility.md): how the chrome and pages reach assistive technology, what is verified, what is not, and how to build accessible UI.
- [Private browsing](private-browsing.md) and [downloads](downloads.md): behavior, boundaries, and tests.
- [Passkeys](passkeys.md): what works today, Apple's entitlement requirement, and open work.
- [Multiple windows](multi-window.md) and [live tab transfers](live-tab-transfer.md): ownership, restoration, and platform limits.
- [Elaris UI](ElarisUI.md): the in-repo UI framework, its Rune provenance and upstream patch adoption.
- [Simpler Elaris UI API plan](elaris-ui-api-plan.md): a component-first application API with automatic theming and semantics.
- [WebExtensions](adr/0003-webextensions-on-ladybird.md) and [archived compatibility research](archive/webextensions/README.md).
- [Architecture decisions](adr/): why major structural choices were made.
- [Benchmarks](../benchmarks/README.md), [webview performance](performance/webview.md), and [memory audit](performance/memory-audit.md): methods, results, and limits.

## Historical notes

- [Completed animation plans](archive/animation/README.md).
- [Ladybird embedding research](ladybird-embedding.md): initial design and investigation, not the current build guide.
- [Quality audit](quality-audit.md): earlier findings and verification results.
- [0.1.0-alpha.2](release-notes/0.1.0-alpha.2.md), [0.1.0-alpha.1](release-notes/0.1.0-alpha.1.md): release-specific notes. See [Install Elaris](install.md) for current package instructions.
