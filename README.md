![Dispatch — Sync Git branches from your Mac menu bar. Repository overview and branch details.](design/dispatch-banner.png)

Dispatch is a macOS menu bar app that keeps Git branches in sync across
multiple repositories.

**[Download Dispatch for macOS](https://github.com/LegacyCodeHQ/dispatch/releases/download/v0.1.2/Dispatch-0.1.2.dmg)** · Apple silicon · macOS 13 or later

We use Dispatch to test what [Buttermilk](https://github.com/LegacyCodeHQ/buttermilk-lang)
can do in a real application. It’s also a working example of how to build
an app with complex behavior using Buttermilk.

For example, what should happen if a remote branch disappears while a push
is in progress? Dispatch pauses syncing for that branch and lets you decide
whether to recreate it. You can explore the rules behind decisions like
this in [dispatch.bm](dispatch.bm) and see how the [native app](rust/app)
uses them.

> [!IMPORTANT]
> **Buttermilk is under active development.** Dispatch uses experimental builds
> of the Buttermilk compiler from the latest development branch. The language
> syntax, compiler behavior, APIs, and generated code are subject to change
> without notice.
>
> This repository will evolve alongside Buttermilk and may use features that
> are not yet available in a stable release.

## License

Dispatch is licensed under the [Apache License 2.0](LICENSE).
See [NOTICE](NOTICE), [third-party licenses](THIRD_PARTY_LICENSES.md),
and [branding guidelines](BRANDING.md) for details.
