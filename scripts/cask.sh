#!/usr/bin/env bash
# Prints the Homebrew cask for the disk image scripts/release-local.sh built.
#
#   bash scripts/cask.sh                       # downloads from the GitHub release
#   bash scripts/cask.sh "file://$PWD/build"   # installs the local file, to test it
#
# The version comes from app/Cargo.toml and the checksum from
# build/GlowKey-<version>.dmg itself, so the cask always describes the bytes
# that were built and checked. The tap (hong4rc/homebrew-tap, Casks/glowkey.rb)
# holds a copy of this output and nothing else.
set -euo pipefail

cd "$(dirname "$0")/.."

VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' app/Cargo.toml | head -1)"
DMG="build/GlowKey-$VERSION.dmg"
[ -f "$DMG" ] || { echo "no $DMG — run scripts/release-local.sh first" >&2; exit 1; }
SHA="$(shasum -a 256 "$DMG" | cut -d' ' -f1)"

# Ruby interpolation, not shell: the cask fills in its own version.
DEFAULT_BASE='https://github.com/hong4rc/glowkey/releases/download/v#{version}'
BASE="${1:-$DEFAULT_BASE}"
BASE="${BASE%/}"

cat <<EOF
cask "glowkey" do
  version "$VERSION"
  sha256 "$SHA"

  url "$BASE/GlowKey-#{version}.dmg"
  name "GlowKey"
  desc "Vietnamese input method in the style of UniKey"
  homepage "https://github.com/hong4rc/glowkey"

  # 13.0 is what the bundle declares (LSMinimumSystemVersion), not a guess.
  # A bare symbol, not the string form: \`">= :ventura"\` is deprecated and warns
  # on every install, and omitting the stanza entirely fails \`brew audit\`.
  depends_on macos: :ventura

  app "GlowKey.app"

  # GlowKey is a background agent holding a CGEventTap. Replacing the bundle
  # underneath a running tap leaves two taps processing every keystroke, so quit
  # it before upgrading or uninstalling rather than after.
  uninstall quit: "io.glowkey.GlowKey"

  # Paths read from settings_store.rs and log.rs, not assumed.
  zap trash: [
    "~/Library/Application Support/GlowKey",
    "~/Library/Logs/GlowKey",
  ]

  caveats <<~EOS
    GlowKey is signed with the project's own certificate, not notarized by
    Apple, so macOS will refuse to open it until you clear the quarantine flag
    once:

      xattr -dr com.apple.quarantine /Applications/GlowKey.app

    It then needs Accessibility permission (System Settings > Privacy & Security
    > Accessibility) to wrap your keyboard layout. The app asks on first launch.

    The grant follows that certificate, so later upgrades keep it. Version 0.1.0
    was signed differently: if GlowKey keeps waiting for the permission while
    the switch is on, remove it from the list and add it again.
  EOS
end
EOF
