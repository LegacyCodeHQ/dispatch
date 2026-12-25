#!/bin/bash
# Only run on an ephemeral GitHub-hosted macOS runner.
set -euo pipefail
[[ ${GITHUB_ACTIONS:-} == true && ${RUNNER_ENVIRONMENT:-} == github-hosted ]]
: "${CERTIFICATE_BASE64:?}" "${CERTIFICATE_PASSWORD:?}" "${NOTARY_KEY_BASE64:?}"
: "${NOTARY_KEY_ID:?}" "${NOTARY_ISSUER:?}" "${SPARKLE_KEY:?}"
umask 077
dir=$(mktemp -d "$RUNNER_TEMP/dispatch.XXXXXXXX")
chain="$dir/release.keychain-db"
trap 'security delete-keychain "$chain" 2>/dev/null || true; rm -rf "$dir"' EXIT
password=$(openssl rand -hex 32)
security create-keychain -p "$password" "$chain"
security set-keychain-settings -lut 7200 "$chain"
security unlock-keychain -p "$password" "$chain"
security list-keychains -d user -s "$chain" "$HOME/Library/Keychains/login.keychain-db"
printf %s "$CERTIFICATE_BASE64" | base64 -D > "$dir/certificate.p12"
printf %s "$NOTARY_KEY_BASE64" | base64 -D > "$dir/notary.p8"
export DISPATCH_UPDATE_KEY="$dir/update.key"
printf %s "$SPARKLE_KEY" > "$DISPATCH_UPDATE_KEY"
unset CERTIFICATE_BASE64 NOTARY_KEY_BASE64 SPARKLE_KEY
security import "$dir/certificate.p12" -P "$CERTIFICATE_PASSWORD" -k "$chain" -T /usr/bin/codesign
unset CERTIFICATE_PASSWORD
security set-key-partition-list -S apple-tool:,apple:,codesign: -s -k "$password" "$chain" >/dev/null
export DEVELOPER_ID='Developer ID Application: Legacy Code Headquarters (OPC) Private Limited (BL8TC7Z8V5)'
security find-identity -v -p codesigning "$chain" | grep -Fq "$DEVELOPER_ID"
export NOTARY_PROFILE=Dispatch-Notary
xcrun notarytool store-credentials "$NOTARY_PROFILE" --keychain "$chain" \
    --key "$dir/notary.p8" --key-id "$NOTARY_KEY_ID" --issuer "$NOTARY_ISSUER" --validate
export DISPATCH_NOTARY_CHAIN="$chain"
unset NOTARY_KEY_ID NOTARY_ISSUER
umask 022
bash packaging/package.sh distribution
