# Dispatch

Dispatch is a macOS menu bar app for syncing Git branches. It uses
[Buttermilk](https://github.com/LegacyCodeHQ/buttermilk-lang) for application rules
and [Rune](https://github.com/anomalyco/rune) for the native interface.

## Build on macOS

Install Xcode with command line tools, Git and Rust via rustup. Cargo uses
the toolchain specified in rust/rust-toolchain.toml. The generated Rust
is committed, so building the app needs no separate code generation.

    cd rust
    cargo build --locked -p dispatch --bin dispatch
    cd ..
    make run

The development app has separate local storage. Use a test repository
when evaluating sync. Both app variants can perform real Git operations.
Run `make release` to build the production app in rust/target/bundle.
Distribution signing and notarization are separate steps.

## Release version

Set the three-part version in `rust/app/Cargo.toml` and increment `BUILD`
in `rust/app/src/version.rs` for each release. Refresh `rust/Cargo.lock`
after changing the package version. About shows both values.

After `make release`, run `rust/target/release/dispatch --release-info`
to print the version, build number, Git tag and disk image filename.
The command only reports names. It creates no tags or disk images.

## Test

Run `make app` with Python 3 available for the application tests, screenshot
comparisons and hover checks. See [the UI test guide](rust/app/README.md).

For the full `make check`, also install Node.js 24 and elan. Check out
buttermilk-lang alongside this repository. The tested compiler revision
is `df4e668ea016a002d7ad510c8dbbfd9cbdfb6c19`.

    (cd ../buttermilk-lang/lean && lake build buttermilk buttermilk-model buttermilk-reference)
    make check

To use a different checkout, pass `BUTTERMILK=/absolute/path/to/buttermilk-lang`.
The checks verify dispatch.bm, compare generated behavior to regression
fixtures, regenerate the Rust crates and test the native adapters.

## Licensing

Dispatch's original code, including the Buttermilk model, generated Rust
application logic, native app and tests, is licensed under the
[Apache License, Version 2.0](LICENSE). See [NOTICE](NOTICE) for attribution
and [TRADEMARKS.md](TRADEMARKS.md) for use of the names and logos.

Dependencies, fonts and third-party icons retain their own licenses.
See [Third-party licenses](THIRD_PARTY_LICENSES.md). After changing the
dependency lockfile or bundled assets, run `python3 rust/notices.py --write`
and review the result before committing.

## Disk images and updates

Run `make dmg` on macOS with Xcode installed for a local preview under
`rust/target/preview/`. It uses ad hoc code signing, a disposable Sparkle
key and an inactive feed URL. Never distribute the preview. It uses the
production bundle identifier and storage.

For distribution, use a dedicated signing Mac with a Developer ID Application
certificate and a saved notarytool Keychain profile. Run `make sparkle-sdk`,
then create the signing key once and securely back it up following the
[Sparkle instructions](https://sparkle-project.org/documentation/).

    rust/target/sparkle-$(cat packaging/sparkle-version)/bin/generate_keys --account com.legacycode.dispatch

Keep this key and the public repository URL stable across releases. Set
`DEVELOPER_ID` to the full certificate name, `NOTARY_PROFILE` to the profile
name and `GITHUB_REPOSITORY` to the public owner/repository. Run
`make distribution` to sign, submit the app and image to Apple for
notarization, staple the tickets and generate a signed Sparkle feed.
The image targets the build Mac's architecture. Use the same architecture
for every release on this feed.

Local builds write files under `rust/target/distribution/<tag>/` without publishing.
Dispatch checks `releases/latest/download/appcast.xml` automatically. The feed
references the versioned DMG for that release. Sparkle prompts before installation.

### Automatic GitHub releases

Restrict the `release` environment to `v*` tags without required reviewers.
Only repository administrators should be able to create, move or delete
these tags. Pushing a version tag authorizes publication.
Configure these environment secrets only in the release repository.

| Secret | Value |
| --- | --- |
| CERTIFICATE_BASE64 | Base64 of the password-protected Developer ID Application .p12 including its signing key |
| CERTIFICATE_PASSWORD | Password for that .p12 |
| NOTARY_KEY_BASE64 | Base64 of the App Store Connect team .p8 file |
| NOTARY_KEY_ID | App Store Connect key ID |
| NOTARY_ISSUER | Issuer ID for that team key |
| SPARKLE_KEY | Contents of the Sparkle key export, already base64 encoded |

Keep signing material outside the checkout. The public key in
`packaging/update-public-key` must match the key trusted by installed apps.
The signing job uses a temporary Keychain on a GitHub-hosted Apple Silicon
runner. The version tag must match the package version and point to a
commit on main. Run `make release && bash packaging/test-release.sh` locally
to check tag validation. Pushing the version tag triggers the workflow.
After testing, signing, notarization and verification succeed, GitHub CLI
uploads the DMG and signed appcast and publishes the release automatically.
GitHub selects the latest release based on version and date. Use a new,
increasing version for each public release. Never move a published tag.
