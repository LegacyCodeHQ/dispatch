#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."
mode=${1:?expected preview or distribution}
case "$mode" in
    preview) identity=-; repo=example/dispatch; signing=(--timestamp=none) ;;
    distribution)
        identity=${DEVELOPER_ID:?set DEVELOPER_ID}
        repo=${GITHUB_REPOSITORY:?set GITHUB_REPOSITORY}
        : "${NOTARY_PROFILE:?set NOTARY_PROFILE}"
        [[ "$identity" == "Developer ID Application: "* && "$repo" =~ ^[a-zA-Z0-9_-]+/[a-zA-Z0-9_.-]+$ ]] || exit 2
        signing=(--options runtime --timestamp) ;;
    *) exit 2 ;;
esac
sdk="$PWD/rust/target/sparkle-$(cat packaging/sparkle-version)"
work=$(mktemp -d "$PWD/rust/target/package.XXXXXXXX")
trap 'rm -rf "$work"' EXIT
mkdir "$work/image" "$work/assets"
app="$work/image/Dispatch.app"
ditto rust/target/bundle/Dispatch.app "$app"
contents="$app/Contents"
plist="$contents/Info.plist"
cp rust/target/distribution/dispatch "$contents/MacOS/dispatch"
framework="$contents/Frameworks/Sparkle.framework"
ditto "$sdk/Sparkle.framework" "$framework"
cp "$sdk/LICENSE" "$contents/Resources/Sparkle-LICENSE"
ln -s /Applications "$work/image/Applications"

if [[ $mode == preview ]]; then
    umask 077
    public=$(swift -e 'import CryptoKit
import Foundation
let key = Curve25519.Signing.PrivateKey()
try key.rawRepresentation.base64EncodedString().write(toFile: CommandLine.arguments[1], atomically: true, encoding: .utf8)
print(key.publicKey.rawRepresentation.base64EncodedString())' "$work/key")
    umask 022
    keys=(--ed-key-file "$work/key")
    base=https://example.invalid/releases
else
    if [[ -n ${DISPATCH_UPDATE_KEY:-} ]]; then
        public=$(swift packaging/public-key.swift "$DISPATCH_UPDATE_KEY")
        keys=(--ed-key-file "$DISPATCH_UPDATE_KEY")
    else
        public=$("$sdk/bin/generate_keys" --account com.legacycode.dispatch -p)
        keys=(--account com.legacycode.dispatch)
    fi
    if [[ "$public" != "$(cat packaging/update-public-key)" ]]; then
        echo "Signing key does not match the installed update key" >&2
        exit 1
    fi
    base="https://github.com/$repo/releases"
fi
[[ "$public" =~ ^[A-Za-z0-9+/]{43}=$ ]] || exit 1
plutil -insert SUPublicEDKey -string "$public" "$plist"
plutil -insert SUFeedURL -string "$base/latest/download/appcast.xml" "$plist"
plutil -insert SUEnableAutomaticChecks -bool YES "$plist"
plutil -insert SUAutomaticallyUpdate -bool YES "$plist"
plutil -insert SURequireSignedFeed -bool YES "$plist"
plutil -insert SURequireFeedBundleIdentifier -bool YES "$plist"
plutil -insert SUVerifyUpdateBeforeExtraction -bool YES "$plist"
sign() { codesign --force "${signing[@]}" --sign "$identity" "$1"; }
notarize() {
    local args=(--keychain-profile "$NOTARY_PROFILE")
    if [[ -n ${DISPATCH_NOTARY_CHAIN:-} ]]; then
        args+=(--keychain "$DISPATCH_NOTARY_CHAIN")
    fi
    xcrun notarytool submit "$1" "${args[@]}" --wait --output-format plist > "$work/result.plist"
    if [[ $(plutil -extract status raw "$work/result.plist") != Accepted ]]; then
        plutil -p "$work/result.plist" >&2
        exit 1
    fi
    xcrun stapler staple "$2"
    xcrun stapler validate "$2"
}
b="$framework/Versions/B"
for part in "$b"/XPCServices/*.xpc "$b/Autoupdate" "$b/Updater.app" "$framework" "$app"; do
    sign "$part"
done
codesign --verify --strict --deep "$app"
bin="$contents/MacOS/dispatch"
strings "$bin" | grep -Fx -- '--verify-updater-startup' >/dev/null
"$bin" --verify-updater-startup
"$bin" --release-info > "$work/info"
tag=$(sed -n 's/^tag=//p' "$work/info")
file=$(sed -n 's/^dmg=//p' "$work/info")
[[ "$tag" == "v$("$bin" --version)" && "$file" == "Dispatch-${tag#v}.dmg" ]]
[[ $(plutil -extract CFBundleVersion raw "$plist") == "$("$bin" --build-number)" ]]
[[ $(plutil -extract CFBundleShortVersionString raw "$plist") == "${tag#v}" ]]
if [[ $mode == distribution ]]; then
    ditto -c -k --keepParent "$app" "$work/app.zip"
    notarize "$work/app.zip" "$app"
fi
dmg="$work/assets/$file"
hdiutil create -fs HFS+ -format UDZO -volname Dispatch -srcfolder "$work/image" "$dmg"
if [[ $mode == distribution ]]; then
    codesign --timestamp --sign "$identity" "$dmg"
    notarize "$dmg" "$dmg"
    spctl -a -vv -t execute "$app"
    spctl -a -vv -t open --context context:primary-signature "$dmg"
fi
hdiutil verify "$dmg"
"$sdk/bin/generate_appcast" "${keys[@]}" --maximum-deltas 0 \
    --download-url-prefix "$base/download/$tag/" "$work/assets"
feed="$work/assets/appcast.xml"
"$sdk/bin/sign_update" "${keys[@]}" --verify "$feed"
signature=$(python3 packaging/verify.py "$feed" "$dmg" "$base/download/$tag/$file" "$plist")
"$sdk/bin/sign_update" "${keys[@]}" --verify "$dmg" "$signature"
dest="$PWD/rust/target/$mode/$tag"
mkdir -p "$dest"
mv "$dmg" "$feed" "$dest/"
echo "Created $dest"
