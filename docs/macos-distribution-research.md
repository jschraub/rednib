# macOS distribution research

Research for [RedNib #153](https://github.com/jschraub/rednib/issues/153). This
records a proposed route, not authorization to install or distribute RedNib.
The user does not yet have authorized access to a work Mac. No employer account
or device policy has been checked, so workplace-specific items below remain
questions for IT/security.

## Decision

Use a versioned Apple Silicon CLI archive as the baseline route. Offer a
Homebrew formula from a RedNib-owned tap as a convenience only after an
immutable stable release, checksum, and approved workplace route exist. Keep
the direct archive usable without Homebrew. Do not treat either route as
approved for an employer-managed Mac until the employer confirms its policy.

The current repository identifies RedNib as a Rust terminal application and
uses version `0.1.0-dev`; it does not establish a stable, published release.
Homebrew core requires a stable upstream release and immutable versioned source
with SHA-256, so core eligibility is not established today. A third-party tap
is a separate option, but Homebrew warns that tap code runs with the user's
privileges; the user must trust the tap and selected formula.
([RedNib `Cargo.toml`](../Cargo.toml);
[Homebrew formula requirements](https://docs.brew.sh/Acceptable-Formulae);
[Homebrew Taps](https://docs.brew.sh/Taps))

## Verified requirements

### Apple signing and notarization

- For software distributed outside the Mac App Store, Apple's notarization
  guidance calls for valid code signatures on all distributed executables,
  a Developer ID certificate, Hardened Runtime, and a secure timestamp. The
  page specifically excludes Mac Distribution, ad hoc, Apple Developer, and
  local development certificates for this purpose.
  ([Apple: Notarizing macOS software before distribution](https://developer.apple.com/documentation/security/notarizing-macos-software-before-distribution))
- Apple's notary service accepts non-app bundles, disk images, and flat
  installer packages as well as apps. Apple says Developer ID software
  distributed outside the Mac App Store must be notarized under its stated
  macOS version/date rules; notarization is an automated security check, not
  App Review. Gatekeeper can retrieve the ticket online. A standalone Mach-O
  executable cannot carry a stapled ticket. For offline validation, test a
  signed and stapled installer package with IT.
  ([Apple: Customizing the notarization workflow](https://developer.apple.com/documentation/security/customizing-the-notarization-workflow))
  ([Apple: Notarizing macOS software before distribution](https://developer.apple.com/documentation/security/notarizing-macos-software-before-distribution))
- For a standalone CLI, Apple's guidance directs non-app targets to
  `notarytool` and `stapler`; both are included with Xcode. Signing and
  notarization therefore belong in the release pipeline, not as a step the
  employee performs on the work Mac.
  ([Apple: Notarizing macOS software before distribution](https://developer.apple.com/documentation/security/notarizing-macos-software-before-distribution))
- Apple's account page lists Mac software notarization and Certificates,
  Identifiers & Profiles as Apple Developer Program member resources. A free
  registered developer account does not list these resources. Apple lists the
  Developer Program annual fee as USD $99, subject to local pricing. Do not
  purchase enrollment as part of this investigation.
  ([Apple: Developer account overview](https://developer.apple.com/help/account/basics/about-your-developer-account);
  [Apple: Enrollment and membership fees](https://developer.apple.com/support/purchase-activation))
- An organization can invite a registered Apple developer to its team and
  grant role-based access to certificates and distribution resources. That
  makes an employer-owned team a possible route if the organization authorizes
  it; no such invitation or access is currently available.
  ([Apple: Developer account overview](https://developer.apple.com/help/account/basics/about-your-developer-account))

### Homebrew

- Homebrew's default Apple Silicon prefix is `/opt/homebrew`. Its documented
  install script explains what it will do and asks for confirmation; routine
  formula installation and updates do not need `sudo` after a supported
  installation, though some casks and services can need elevation.
  ([Homebrew: Installation](https://docs.brew.sh/Installation))
- Homebrew supports non-admin accounts when the prefix is writable or
  provisioned for them. On macOS, the `.pkg` route is Apple Silicon-only and
  can provision the default prefix for a selected user. This is a Homebrew
  capability, not evidence that an employer permits it.
  ([Homebrew: Installation](https://docs.brew.sh/Installation))
- Formulae install/build from upstream source; casks install precompiled
  upstream binaries. For `homebrew/core`, software must have a stable release,
  immutable release/tag/revision, and downloaded archives must be verified
  with SHA-256. Proprietary or platform-specific binary-only software belongs
  in a cask, while a CLI built from RedNib source is the formula-shaped
  candidate.
  ([Homebrew: `brew(1)` terminology](https://docs.brew.sh/Manpage);
  [Homebrew: Acceptable Formulae](https://docs.brew.sh/Acceptable-Formulae))
- A tap can be installed by its qualified name, and Homebrew updates its
  repository as part of `brew update`. Homebrew warns that tap code runs with
  user privileges. A third-party tap does not receive Homebrew core's review
  or imply workplace approval.
  ([Homebrew: Taps](https://docs.brew.sh/Taps))
- Homebrew's official install requirements currently identify Apple Silicon
  and macOS 15 or later as supported configurations. Installing bottles/casks
  on Apple Silicon does not require Xcode developer tools; building formulae
  from source does.
  ([Homebrew: Installation](https://docs.brew.sh/Installation))

### Managed-workplace constraints

- Apple documents that device-management services can install apps and
  packages on managed Macs, and can install packages on supervised Macs;
  package distribution through that route requires a signature verifiable by
  the device. Apple's managed app documentation says supervised devices can
  install apps silently, while otherwise the user is prompted to approve.
  ([Apple Platform Deployment: Distribute packages to Mac computers](https://support.apple.com/guide/deployment/distribute-packages-to-mac-computers-dep873c25ac4/web);
  [Apple Platform Deployment: Distribute managed apps](https://support.apple.com/guide/deployment/distribute-managed-apps-dep575bfed86/web))
- These documents describe available management mechanisms, not this
  employer's rules. It is **unverified** whether the work Mac permits user
  installs, Homebrew, external binaries, adding a tap, modifying `PATH`,
  running unsigned/unnotarized software, use of a personal Apple account, or
  self-service upgrades. Ask the device owner/IT and security approver before
  attempting any of them. Do not bypass MDM, Gatekeeper, endpoint controls,
  code-signing checks, or administrator restrictions.

## Proposed CLI installation and upgrade steps

These are release/operator steps to validate later on an authorized Apple
Silicon Mac. They are not permission to run them now.

### Direct archive

1. Release a versioned `aarch64-apple-darwin` archive containing the `rednib`
   executable and a SHA-256 checksum through an approved release channel.
   Sign the executable with Developer ID and notarize the CLI distribution
   by submitting a ZIP of the signed binary with `notarytool`. Check acceptance
   and the log, then package the identical executable in the release tarball.
   Publish the checksum alongside the
   archive. (Apple requires valid Developer ID signatures and notarization
   for the applicable outside-App-Store distribution; Homebrew's source
   policy independently requires checksummed immutable archives.)
   ([Apple notarization requirements](https://developer.apple.com/documentation/security/notarizing-macos-software-before-distribution);
   [Homebrew source requirements](https://docs.brew.sh/Acceptable-Formulae))
2. The recipient downloads the archive and checksum from the approved source,
   verifies the checksum, extracts it, and installs `rednib` into a user-owned
   executable directory on `PATH` (for example `~/.local/bin`). Do not ask the
   recipient to remove quarantine or weaken macOS security controls. If
   Gatekeeper or workplace controls block launch, stop and route the issue to
   IT.

   Example for a release that publishes `rednib-aarch64-apple-darwin.tar.gz`
   and a matching checksum file:

   ```sh
   set -e
   shasum -a 256 -c rednib-aarch64-apple-darwin.tar.gz.sha256
   tar -xzf rednib-aarch64-apple-darwin.tar.gz
   codesign --verify --strict --verbose=2 rednib
   install -d "$HOME/.local/bin"
   install -m 0755 rednib "$HOME/.local/bin/rednib"
   cmp rednib "$HOME/.local/bin/rednib"
   ```

   The archive/checksum filenames and executable path must match the actual
   release. Apple documents `codesign --verify` for checking a code signature;
   the checksum check is the separate release-integrity check.
   ([Apple: Resolving common notarization issues](https://developer.apple.com/documentation/security/resolving-common-notarization-issues))
3. For an upgrade, fetch the new version and checksum through the same
   approved channel, verify the checksum and signature before replacing the
   existing executable. Use a fresh directory and confirm the installed
   bytes match the approved release:

   ```sh
   set -e
   shasum -a 256 -c rednib-aarch64-apple-darwin.tar.gz.sha256
   tar -xzf rednib-aarch64-apple-darwin.tar.gz
   codesign --verify --strict --verbose=2 rednib
   install -m 0755 rednib "$HOME/.local/bin/rednib"
   cmp rednib "$HOME/.local/bin/rednib"
   ```

   Preserve local configuration and review data; do not bundle or overwrite
   user data as part of the binary update.

The extraction/install mechanics are a proposed CLI packaging convention,
not a claim that Apple prescribes a particular directory or command. The
release must be tested for its actual Gatekeeper behavior before this is
called verified.

### Homebrew from a RedNib tap

1. After a stable release is available, publish a formula that points to the
   immutable source archive and declares its SHA-256. Test the formula and
   bottle/source build on the supported Apple Silicon/macOS matrix before
   advertising it. Core submission is optional and subject to Homebrew's
   acceptance requirements; otherwise use a dedicated third-party tap with a
   clear trust warning.
2. If, and only if, the employer approves Homebrew and the tap, the proposed
   first install is:

   ```sh
   brew tap jschraub/rednib
   brew install jschraub/rednib/rednib
   ```

   The fully qualified formula form follows Homebrew's tap documentation.
   ([Homebrew: Taps](https://docs.brew.sh/Taps))
3. Proposed upgrade:

   ```sh
   brew update
    brew upgrade jschraub/rednib/rednib
   ```

   Homebrew documents `brew upgrade` as the upgrade operation and tap
   repositories update with `brew update`.
   ([Homebrew: `brew(1)`](https://docs.brew.sh/Manpage);
   [Homebrew: Taps](https://docs.brew.sh/Taps))
4. If `brew` is not installed and IT approves the user-managed setup, follow
   Homebrew's official install instructions and inspect its stated actions
   before confirming. Do not run an installer, request admin elevation, or
   assume a non-admin setup is permitted without approval.
   ([Homebrew: Installation](https://docs.brew.sh/Installation))

Homebrew installing a formula does not replace the need to sign/notarize
RedNib's externally distributed executable. Nor does an approved formula
automatically authorize installation on a managed machine.

## Compliant fallback

If personal installation or a tap is not approved, ask IT to package and deploy
the same signed/notarized, versioned CLI through its managed software channel.
Apple documents signed package distribution through device management; an
employer can instead direct the user to its approved internal package
catalogue. Until there is approval and a supplied package, the compliant
fallback is **do not install RedNib on the work Mac**. Continue development
with synthetic/test environments and defer hands-on validation to authorized
M10 access. No bypass or ad hoc copying into protected locations is a
fallback.
([Apple Platform Deployment: Distribute packages to Mac computers](https://support.apple.com/guide/deployment/distribute-packages-to-mac-computers-dep873c25ac4/web);
[RedNib M10 validation note](submission.md))

## Questions and blockers to resolve before M10

1. **Employer authorization:** Is RedNib allowed on this managed Mac? Which
   software catalog, deployment route, source host, and release cadence are
   approved?
2. **Privilege and policy:** Is a user-owned Homebrew prefix permitted? Is
   installation/upgrading of a CLI under the user's home permitted? Are
   third-party taps, release downloads, and changing `PATH` allowed? Does
   endpoint security require an IT allow-list or managed deployment?
3. **Signing identity:** Will RedNib obtain a Developer ID through an
   authorized organization team, or is an individual paid membership actually
   required? Who owns and safeguards the signing/notary credentials? No
   membership purchase or certificate use is authorized by this research.
4. **Release readiness:** RedNib currently has a development version and no
   verified stable macOS archive, signing pipeline, notarization result,
   checksum publication, Homebrew formula, or Apple Silicon installation
   evidence. These remain release blockers.
5. **Live verification:** On an authorized Mac, verify signature, notarization
   ticket, first launch, execution from the chosen location, upgrade and
   rollback behavior, and workplace security/MDM response. Capture the
   administrator-approved outcome, not a workaround.

**M10 gate:** Do not claim an approved macOS installation path until the
employer answers questions 1–2 and the team resolves the signing/release
questions. Escalate those blockers before M10 hands-on validation, as issue
#153 requires.

## Sources

- [Apple — Notarizing macOS software before distribution](https://developer.apple.com/documentation/security/notarizing-macos-software-before-distribution)
- [Apple — Developer account overview](https://developer.apple.com/help/account/basics/about-your-developer-account)
- [Apple — Enrollment and membership fees](https://developer.apple.com/support/purchase-activation)
- [Apple Platform Deployment — Distribute packages to Mac computers](https://support.apple.com/guide/deployment/distribute-packages-to-mac-computers-dep873c25ac4/web)
- [Apple Platform Deployment — Distribute managed apps](https://support.apple.com/guide/deployment/distribute-managed-apps-dep575bfed86/web)
- [Homebrew — Installation](https://docs.brew.sh/Installation)
- [Homebrew — Acceptable Formulae](https://docs.brew.sh/Acceptable-Formulae)
- [Homebrew — Taps](https://docs.brew.sh/Taps)
- [Homebrew — `brew(1)`](https://docs.brew.sh/Manpage)
- [RedNib — `Cargo.toml`](../Cargo.toml)
- [RedNib — submission and recovery](submission.md)
