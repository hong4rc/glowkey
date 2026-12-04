## Install

With Homebrew:

```
brew install --cask hong4rc/tap/glowkey
```

Or download the disk image below and drag **GlowKey** to Applications.

macOS will refuse to open it the first time. The app is signed with the
project's own certificate but not notarized by Apple, so Gatekeeper quarantines
it. It is not damaged. Clear the flag once:

```
xattr -dr com.apple.quarantine /Applications/GlowKey.app
```

Open GlowKey. It asks for the **Accessibility** permission and starts by itself
once you grant it in System Settings → Privacy & Security → Accessibility.
The grant follows the certificate, so later updates keep it.

Coming from 0.1.0, which was signed differently: if GlowKey keeps waiting for
the permission while its switch is on, remove it from the list and add it again.

Notarization needs a paid Apple Developer account, which this project does not
have. That is a deliberate choice, not an oversight.

## Notes

- Vietnamese input does not work in password fields, or anywhere while an
  application holds Secure Keyboard Entry: macOS withholds those keystrokes
  from every event tap, GlowKey included. The menu bar shows a padlock then.
- Terminals and code editors are excluded by default, on purpose.
  ⌃⇧E toggles the app you are in.
