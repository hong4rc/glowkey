#!/usr/bin/env bash
# Builds the release disk image on this machine, signed with the project's
# certificate, and checks it before anything is published.
#
#   bash scripts/release-local.sh           # build/GlowKey-<version>.dmg
#   bash scripts/release-local.sh --trial   # a trial build: dirty tree or released
#                                           # version allowed, not for publishing
#
# ## Why the release is built here and not in CI
#
# macOS keeps one Accessibility grant per bundle identifier, bound to the
# designated requirement of the build that was granted. CI has no signing key,
# so a CI release is signed ad-hoc and its requirement is a hash of the code:
# every `brew upgrade` dropped the grant, and a Homebrew copy and a
# `just install` copy on the same machine could never both hold it, because
# they were signed differently. Signed here with the "GlowKey Developer"
# certificate, every release and every local install share one requirement,
# `identifier "io.glowkey.GlowKey" and certificate leaf = H"<sha1>"`, and one
# grant covers them all. The key never leaves this keychain. See
# docs/decisions/0006-stable-signing-identity.md.
#
# ## The certificate is pinned
#
# scripts/release-certificate.sha1 holds the SHA-1 of the certificate releases
# are signed with. A release signed by any other certificate (a new machine
# whose setup-signing.sh made a fresh one, say) would silently drop every
# user's grant, so this script refuses it, and so does the workflow that checks
# the published disk image. Moving machines means exporting the identity from
# Keychain Access and importing it on the new one, not creating a new one.
#
# ## Then
#
# The script prints the steps that publish what it built: tag, GitHub release,
# and the cask in hong4rc/homebrew-tap, written by scripts/cask.sh from this
# exact disk image. Install that cask from the local file first.
set -euo pipefail

cd "$(dirname "$0")/.."
ROOT="$(pwd)"

TRIAL=false
for arg in "$@"; do
    case "$arg" in
    --trial) TRIAL=true ;;
    *)
        echo "unknown option '$arg' (expected '--trial')" >&2
        exit 2
        ;;
    esac
done

IDENTITY="${GLOWKEY_SIGN_IDENTITY:-GlowKey Developer}"
EXPECTED_LEAF="$(tr -d '[:space:]' < "$ROOT/scripts/release-certificate.sha1" | tr '[:upper:]' '[:lower:]')"
VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' app/Cargo.toml | head -1)"
APP="$ROOT/build/GlowKey.app"
DMG="$ROOT/build/GlowKey-$VERSION.dmg"

fail() {
    echo "release-local: $*" >&2
    exit 1
}

# A release is a commit, so that the version and the hash in the About window
# and on the STARTUP line name something that exists.
if [ "$TRIAL" = false ] && [ -n "$(git status --porcelain)" ]; then
    fail "the working tree has uncommitted changes; commit them, or pass --trial for a build not meant for publishing"
fi
if [ "$TRIAL" = false ] && git rev-parse -q --verify "refs/tags/v$VERSION" >/dev/null; then
    if [ "$(git rev-parse "v$VERSION^{commit}")" != "$(git rev-parse HEAD)" ]; then
        fail "tag v$VERSION already exists and is not HEAD; bump the version in app/Cargo.toml"
    fi
fi

# Never fall back to ad-hoc here, unlike build-app.sh: an ad-hoc release is the
# problem this script exists to prevent.
IDS="$(security find-identity -p codesigning 2>/dev/null || true)"
if [ "${IDS#*"$IDENTITY"}" = "$IDS" ]; then
    fail "no signing identity \"$IDENTITY\" in the keychain; import the release identity (do not create a new one: see the header)"
fi

echo "==> Testing"
cargo test --workspace --quiet

bash "$ROOT/scripts/build-app.sh" release release

echo "==> Checking the signature"
codesign --verify --deep --strict "$APP" || fail "codesign --verify failed on $APP"
REQUIREMENT="$(codesign -d -r- "$APP" 2>&1 | sed -n 's/^#* *designated => //p')"
LEAF="$(printf '%s' "$REQUIREMENT" | sed -n 's/.*certificate leaf = H"\([0-9a-fA-F]*\)".*/\1/p' | tr '[:upper:]' '[:lower:]')"
if [ -z "$LEAF" ]; then
    fail "the app is not signed with a certificate (designated requirement: $REQUIREMENT)"
fi
if [ "$LEAF" != "$EXPECTED_LEAF" ]; then
    fail "signed with certificate $LEAF, but releases are pinned to $EXPECTED_LEAF (scripts/release-certificate.sha1); every user would lose the grant"
fi

# The privacy guard, against the binary that ships: a keystroke-observing input
# method must not link a networking framework.
echo "==> Checking the shipped binary links no networking framework"
BIN="$APP/Contents/MacOS/GlowKey"
[ -x "$BIN" ] || fail "no binary at $BIN"
if otool -L "$BIN" | grep -Ei '/Network\.framework|CFNetwork|/libcurl'; then
    fail "the shipped GlowKey links a networking framework"
fi

bash "$ROOT/scripts/make-dmg.sh"
SHA="$(shasum -a 256 "$DMG" | cut -d' ' -f1)"
printf '%s  %s\n' "$SHA" "$(basename "$DMG")" > "$DMG.sha256"

if [ "$TRIAL" = true ]; then
    echo
    echo "==> Trial build: $DMG ($SHA)"
    echo "    Not for publishing. Install it with step 1 below to test it."
fi

cat <<EOF

==> Release $VERSION is ready: $DMG
    sha256:      $SHA
    Requirement: $REQUIREMENT

Next, in order. Nothing above left this machine.

  1. Install it with Homebrew from the local file, and check it starts
     without asking for the permission again:
       brew tap-new --no-git glowkey/local    # once
       bash scripts/cask.sh "file://$ROOT/build" > "\$(brew --repo glowkey/local)/Casks/glowkey.rb"
       brew install --cask --force glowkey/local/glowkey

  2. Publish (as hong4rc):
       git tag v$VERSION && git push origin main v$VERSION
       gh release create v$VERSION "$DMG" --repo hong4rc/glowkey \\
         --title "GlowKey v$VERSION" --notes-file docs/release-notes.md
     The Release workflow then checks the published disk image.

  3. Update the tap from the same disk image:
       bash scripts/cask.sh > /opt/homebrew/Library/Taps/hong4rc/homebrew-tap/Casks/glowkey.rb
EOF
