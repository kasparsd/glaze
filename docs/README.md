# Docs

Shared documentation for the glaze monorepo. The TypeScript codec in
`packages/protocol-ts` is the canonical implementation; the Rust and Swift
clients are ports held to it by the vectors in [`../conformance`](../conformance).

| Area | File |
|---|---|
| Architecture (apps, packages, how a protocol change flows) | [architecture.md](architecture.md) |
| Roadmap: every open item with priority and complexity | [roadmap.md](roadmap.md) |
| Protocol coverage / state of the reverse | [protocol/coverage.md](protocol/coverage.md) |
| Normative wire spec | [protocol/spec.md](protocol/spec.md) |
| Glaze supporter license format v1 (Glaze's own, not Backblaze) | [protocol/license-v1.md](protocol/license-v1.md) |
| Raw capture log (evidence behind the spec) | [protocol/capture-log.md](protocol/capture-log.md) |
| Capture plan (experiments still to run) | [protocol/capture-plan.md](protocol/capture-plan.md) |
| Live API verification report | [protocol/api-verification.md](protocol/api-verification.md) |
| Client version history (27 macOS builds, 8.5 → 10.0.4: what changed and what didn't) | [protocol/client-revisions.md](protocol/client-revisions.md) |
| Protocol parity: where Glaze uploads still differ from the official client, and the plan | [approach/protocol-parity.md](approach/protocol-parity.md) |
| Exclusions: the official client’s list, which Glaze uses | [approach/exclude-rules.md](approach/exclude-rules.md) |
| Takeover from the official client: how it was verified | [approach/backblaze-takeover-verification.md](approach/backblaze-takeover-verification.md) |
| Reverse-engineering methodology | [approach/methodology.md](approach/methodology.md) |
| Backup engine design | [approach/engine-design.md](approach/engine-design.md) |
| One engine, in Rust (decision and what each language owns) | [approach/one-engine.md](approach/one-engine.md) |
| Recovery of a self-hosted backup (recovery key, encrypted catalog) | [approach/recovery.md](approach/recovery.md) |
| macOS app contract (JSON schemas, commands, wording rules) | [approach/macos-app.md](approach/macos-app.md) |
| App updates outside the app stores (Sparkle on macOS; Windows and Linux options) | [approach/app-updates.md](approach/app-updates.md) |
| Supporter licenses for every Psss app (Stripe Managed Payments, Cloudflare Worker, offline tokens) | [approach/licensing.md](approach/licensing.md) |
| Backups and drives (data model; maps Backblaze's computer/drive to prefixes) | [approach/backups-and-drives.md](approach/backups-and-drives.md) |
| Self-hosting: server sign-in modes | [approach/self-hosting-auth.md](approach/self-hosting-auth.md) |
| Client apps: shared design (anatomy, model, decisions) | [apps/client-apps.md](apps/client-apps.md) |
| Destinations: own Glaze server or Backblaze, and how setup and sign-in adapt | [apps/destinations.md](apps/destinations.md) |
| Client apps per platform | [macOS](apps/macos.md), [Windows](apps/windows.md), [Linux](apps/linux.md), [iOS](apps/ios.md) |
| Running a server (durability, backups, systemd/launchd) | [apps/server.md](apps/server.md) |
| UI mocks, every surface and state | [mocks.md](mocks.md) |
| Renaming Glaze (brief and options, history) | [naming/](naming/) |
| Notes & reality checks | [notes/](notes/) |

> Interoperability/research project; not affiliated with or endorsed by Backblaze.
