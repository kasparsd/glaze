# Agent instructions

These rules apply to every agent working in this repository: human-directed sessions,
subagents and automated jobs.

## Product direction

Glaze ships first as a replacement for the official Backblaze Personal Backup client. The
self-hosted Glaze server is for local testing and an alternative destination; it is not the
lead product. (Decided 2026-12-10.)

## Protocol: on Backblaze, upload exactly what the official client uploads

On a **Backblaze destination**, the data Glaze uploads and the metadata that goes with it must
match what the official client sends:

- payload envelope, compression and key sealing
- chunk and batch sizing
- fileIds, fguids and chunk headers
- the `bz_done` / `bz_comb` catalog

On Backblaze, Glaze improves only client-side logic and behaviour: detecting what needs
uploading, scheduling, the local index, resource use and the interface. Don't invent a
Glaze-only wire format, payload, catalog or endpoint for Backblaze. Where the official behaviour
is unknown, say so and propose a capture or check; don't guess.

**Match where it matters, not every internal.** (Decided 2026-12-12.) Copy an official behaviour
only when it affects one of these:

- correctness: the server stores, lists and restores the files;
- data safety: nothing makes the server drop, age out or forget files;
- what the user sees: the website, the restore app, the official client after a switch back.

Where production already accepts Glaze's form and nothing visible differs, don't copy an official
internal that adds client state or complexity (bucketing rules, key order, counters). Record it in
the parity doc as an **accepted difference**, with the production evidence, and move on. Reopen it
only if production starts refusing it or a visible difference appears. Gaps that remain today, and the
order to close them, are in [docs/approach/protocol-parity.md](docs/approach/protocol-parity.md).

## Self-hosted destinations: both protocols, chosen per destination

The official envelope (AES-128-CBC without a MAC, RSA PKCS#1 v1.5 key sealing, SHA-1 integrity)
is what Backblaze connections must use. A self-hosted Glaze destination supports **both**,
chosen by one per-destination setting (proposed: `protocol = backblaze | glaze`, set with a flag
such as `--protocol backblaze` when the destination is added):

- **`glaze` (the default for self-hosted):** a modern, authenticated envelope (for example an
  AEAD cipher with a modern key-wrapping scheme) and its own catalog, for people who use the
  self-hosted server as their real destination.
- **`backblaze`:** the official envelope, sizing, ids and catalog, byte for byte what Backblaze
  gets. The e2e tests use it, so the Backblaze path is tested locally without touching
  production. The server keeps accepting and checking this mode.

Rules:

- The engine picks the protocol from the destination's setting, in one place, never from a
  per-chunk guess. A Backblaze destination is always `backblaze` and can't be switched.
- Data written by a shipped build, in either protocol, stays readable. No Glaze build has run
  outside test hosts (decided 2026-12-12), so readers and migrations for earlier test formats were
  removed. From the first release on, keep every format a release has written readable.
- Document any `glaze`-only format in `docs/protocol/` as Glaze's own, clearly separated from the
  reverse-engineered Backblaze spec.

## User interfaces: platform components, not imitations

Glaze apps must look and behave like they were built by the platform vendor. Build every
interface from the platform's standard components and follow the platform's interface
guidelines.

### Apple platforms (`apps/glaze-macos`, future iOS)

Follow Apple's Human Interface Guidelines:
**https://developer.apple.com/design/human-interface-guidelines/**

Read the pages for the surface you are changing before writing code. The most relevant pages
for the macOS app:

- [Designing for macOS](https://developer.apple.com/design/human-interface-guidelines/designing-for-macos)
- [The menu bar](https://developer.apple.com/design/human-interface-guidelines/the-menu-bar), which covers menu bar extras
- [Materials](https://developer.apple.com/design/human-interface-guidelines/materials), which covers Liquid Glass
- [Windows](https://developer.apple.com/design/human-interface-guidelines/windows),
  [Toolbars](https://developer.apple.com/design/human-interface-guidelines/toolbars),
  [Search fields](https://developer.apple.com/design/human-interface-guidelines/search-fields)
- [Accessibility](https://developer.apple.com/design/human-interface-guidelines/accessibility)
- [SwiftUI documentation](https://developer.apple.com/documentation/swiftui)

Rules:

1. **Use the system component when one exists.** That includes:
   - `Button` with a system style
   - `Toggle`, `Picker` (including `.radioGroup` and `.segmented`), `TextField`, `SecureField`
   - `Form` with `.formStyle(.grouped)`, `List`, `Table`, `NavigationSplitView`, `.inspector`
   - `.toolbar`, `.searchable`, `.navigationTitle`, `ContentUnavailableView`, `ProgressView`,
     `GroupBox`, `LabeledContent`, `Menu`, alerts, sheets and `MenuBarExtra`

   Don't redraw these with shapes (`RoundedRectangle`, `Capsule`, `Circle`), hover handlers
   or hand-made backgrounds.
2. **Never build look-alikes of system controls.** No drawn title bars, back buttons, search
   fields, toolbars, radio cards, segmented controls or list rows.
3. **Let the system apply Liquid Glass.** On macOS 26 and later, standard toolbars, buttons,
   menus, sidebars and menu bar extras get glass automatically. Use `glassEffect`,
   `GlassEffectContainer` or the `.glass` / `.glassProminent` button styles only where the HIG
   calls for glass on custom content. Never use them to make an imitation look native.
4. **Support older macOS through availability, not reimplementation.**
   - The deployment target is macOS 13.
   - Gate newer APIs with `if #available(macOS NN, *)`. Fall back to the system component
     that existed on the older release, never to a drawn copy of the new one.
   - Ship universal binaries (`arm64` + `x86_64`) for both the app and the bundled `bzclient`.
   - The build must have zero availability warnings.
5. **Tests and snapshots never shape the product UI.** If a snapshot renderer can't draw a
   system control, change the renderer or accept and document the limitation. Don't swap in
   fake controls to make images look right.
6. **Custom UI needs a reason.** Before adding a custom-drawn view, confirm that no system
   component fits. Then name the HIG page that supports the choice in the code comment and
   the commit message. Purely informational graphics, such as a status badge, are fine.
7. **Keep the guidelines that are already part of the product:**
   - text styles, not fixed point sizes
   - semantic colours
   - SF Symbols, with template images in the menu bar
   - support for Reduce Motion, Reduce Transparency and Increase Contrast
   - keyboard navigation, with `.defaultAction` / `.cancelAction` on dialog buttons
   - VoiceOver labels
8. **Check the result.** Look at every snapshot you produce, in light and dark. Where you
   can, also look at the real running app. When you can't, say in your report which
   behaviour you only saw in snapshots.

### Other platforms (future clients)

Apply the same rules with each platform's own guidelines and standard controls:

- Windows: [Windows app design (Fluent)](https://learn.microsoft.com/en-us/windows/apps/design/)
- Linux (GNOME): [GNOME Human Interface Guidelines](https://developer.gnome.org/hig/)

### Mocks (`apps/mocks`)

The mocks mirror the implementation. When a native surface changes, update its mock to show
the same standard layout, such as a toolbar search field, an inspector or a grouped form.
Keep the Implemented / Future / Not built yet labels accurate.

Product wording rules, such as never calling a Backblaze upload "backed up", are in
`docs/approach/macos-app.md`.
