#!/usr/bin/env bash
# Builds target/bundle/Ook.app (#105, ADR-0004): the `dist` profile's binary, stripped,
# apps/macos/Info.plist and the icon, signed with the local Apple Development identity of team
# F2MP7G7FM5. Local only; it reads the login keychain's identities and changes nothing
# machine-wide. No entitlements are passed, so the app is not sandboxed (ADR-0006). The binary's
# dSYM is kept in ook-dsyms/macos beside the main checkout (scripts/save-dsym.sh): a crash report
# from this build is read with it.
#
# OOK_SIGN_IDENTITY overrides the identity (a SHA-1 hash or a name from
# `security find-identity -v -p codesigning`).
set -euo pipefail

team=F2MP7G7FM5
cd "$(dirname "$0")/.."

# The identity: an Apple Development certificate whose team (OU) is $team.
identity=${OOK_SIGN_IDENTITY:-}
if [ -z "$identity" ]; then
    while read -r hash name; do
        # `security find-certificate -Z -p` prints each match as "SHA-1 hash: H" then its PEM.
        subject=$(security find-certificate -a -c "$name" -Z -p 2>/dev/null |
            awk -v h="$hash" '/^SHA-1 hash:/ {on = ($3 == h)} on && /BEGIN CERT/ {pem = 1} pem && on {print} /END CERT/ {pem = 0}' |
            openssl x509 -noout -subject 2>/dev/null || true)
        if [[ $subject == *"OU=$team"* ]]; then identity=$hash; break; fi
    done < <(security find-identity -v -p codesigning | sed -nE 's/^ *[0-9]+\) ([0-9A-F]{40}) "(Apple Development:[^"]*)".*/\1 \2/p')
fi
: "${identity:?bundle-macos: no valid Apple Development identity for team $team in the keychain (security find-identity -v -p codesigning)}"

# Before the build, not after it: the build takes minutes.
for tool in jq plutil codesign; do
    command -v "$tool" >/dev/null || { echo "bundle-macos: $tool is needed and not on PATH" >&2; exit 1; }
done

version=$(cargo metadata --no-deps --format-version 1 | jq -r '.packages[] | select(.name == "ook-macos") | .version')
timeout 3000 cargo build --profile dist -p ook-macos
bin=target/dist/ook-macos

app=target/bundle/Ook.app
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp "$bin" "$app/Contents/MacOS/ook-macos"
cp assets/icons/icon.icns "$app/Contents/Resources/Ook.icns"
# The third-party notices (#170, #206): the file the Settings screen shows, beside the icon.
cp crates/ook-ui/NOTICES.txt "$app/Contents/Resources/NOTICES.txt"
# Keep the dSYM, then strip, then sign.
scripts/save-dsym.sh macos "$bin.dSYM"
strip "$app/Contents/MacOS/ook-macos"
sed "s/@VERSION@/$version/g" apps/macos/Info.plist > "$app/Contents/Info.plist"
plutil -lint "$app/Contents/Info.plist" >/dev/null

codesign --force --sign "$identity" "$app"
codesign --verify --deep --strict "$app"
echo "bundle-macos: $app (version $version, identity $identity)"
