# Rename options

Date: 2026-12-11. Answers [rename-brief.md](rename-brief.md).

> **Decision 2026-12-12: Psss is the maker brand.** `psss.app` is the maker, store and license
> brand for every app (this one and a planned password manager); licenses are shared across apps
> ([licensing.md](../approach/licensing.md)). The product's own name is still open. Leaning
> toward a name presented as "<name>, from Psss" rather than "Psss Backups", so a problem with
> the Backblaze side can't dent trust in the password manager. Clear "Psss" as a trademark
> (classes 9 and 42, EU and US) before launch.

**This is not legal clearance.** It is a first pass using web searches. Before committing to a
name, run a real trademark search (USPTO, EUIPO, UK IPO) in classes 9 and 42, and check the
domains, App Store, GitHub org and npm/crates names directly.

Key: **[S]** = found by a web search on 2026-12-11. **[J]** = my judgement or general
knowledge, not checked by search. Domain availability was **not** checked with a registrar.
Web search can only show whether a site or product turns up, so treat every domain note as
"seen in use" or "nothing seen", never as "available".

## Raw candidates

**Qualify the current name**
- Glaze Backup: keeps everything, adds a generic word.
- Glaze for Backblaze: descriptive, but leans on the Backblaze mark in the name itself.
- getglaze / useglaze: domain workarounds, not a different name.
- Glazed: past tense, "already coated".

**Plays on Backblaze's parts (fire, back)**
- Ember: what's left of a fire, kept alive.
- Hearth: home fire, warmth, home base.
- Banked: "banking a fire" keeps embers overnight.
- Stoke: tend the fire.
- Cinder: burnt remains.
- Kindling: what starts a fire.
- Hob: the shelf beside a fire that keeps things warm.
- Tinder: taken by the dating app [J].
- Pilot (pilot light): always on, small.
- Firebank: compound of fire + bank.

**Baking and pottery**
- Kiln: fires the glaze.
- Glost: the potter's word for the glaze firing.
- Bisque: the first firing, before glaze.
- Overglaze: the coat on top of the glaze.
- Enamel: hard protective coat.
- Crust: outer protective layer.
- Crumb: the inside of a bake.
- Bakeup: bake + backup pun.
- Muffin: the mark itself.
- Proof: dough rising; also "proof" as evidence.
- Glazier: someone who glazes (glass trade).

**Protection and keeping**
- Larder: cool room where food is kept for later.
- Pantry: store cupboard.
- Crock: glazed jar that keeps food.
- Cellar: cool store.
- Hutch: a cabinet or a small house.
- Tuck: tuck away.
- Coat: the glaze's role.

**Coined or compound**
- Mufflin, Kilnly, Glazely, Embery, Glostly, Larderly: variants for if the real word is
  taken.

## Shortlist

| Name | Story | Say it | Conflicts found | Domain notes | Backblaze-confusion risk | Fit with mark |
|---|---|---|---|---|---|---|
| **Larder** | A cool room where food is kept safe for later. Calm, homely, doesn't overclaim. | LAR-der | [S] Several small food apps: Larder (iOS food-waste app), Larder: Family Meal Planner, Hovenly Larder, Larder: Mise en Go (Android), an open-source recipe manager, a Product Hunt kitchen tool. None in software tools, backup or storage. | [S] No page on larder.app turned up. One meal planner uses uselarder.uk. .com not checked [J likely taken]. | Low [J]: no fire or "back" reference. | Good [J]: a muffin kept in a larder. Caramel palette stays. |
| **Hearth** | The home fire. A quiet nod to "blaze" without copying it. | harth | [S] Hearth — Home Maintenance Tracker (iOS). No backup or storage product seen. [J] "Hearthstone" (Blizzard game) is a well-known nearby mark. | Not seen. [J] .com very likely taken. | Low–medium [J]: fire family, but a different word and feel. | Fair [J]: warmth fits; the muffin "baked at the hearth" works, but a new mark could be a hearth glow. |
| **Bakeup** | Bake + backup. Says what it does with a wink; keeps the muffin. | BAKE-up | [S] No product by that name found. Nearest: Bakup.io, a server backup service. | Not seen. | Low [J]. | Strong [J]: the muffin is the bake. |
| **Glost** | Potters' term for the glaze firing, which hardens the glaze into a coat. | glost (rhymes with "lost") | [S] One low-quality download page for a "Glost" VPN-style app; no official source. | [S] No page on glost.app turned up. | Low [J]. | Strong [J]: still the glaze story. **Risk [J]:** sounds like "ghost" and "lost", bad words for a backup app. |
| **Bisque** | The first firing, before the glaze goes on. | bisk | [S] Software Bisque (astronomy software, TheSkyX); Bisq (crypto exchange, different spelling). Nothing in backup or storage. | [S] No page on bisque.app turned up. | Low [J]. | Good [J]: pottery and cream colour. **Risk [J]:** people say "bis-kay"; it also reads as soup. |
| **Crock** | A glazed jar that keeps food. | krok | [S] No product by that name in backup found. | Not checked. | Low [J]. | Good [J]: a glazed pot. **Risk [J]:** "a crock" is slang for nonsense. |
| **Stoke** | Tend the fire so it keeps going. | stohk | [S] Stoke (surf app, itch.io), Stoke Video (Mac App Store), Stoke Level (skydiving), StokeSync. Nothing in backup. | Not checked. | Medium [J]: a fire verb, close to the Backblaze theme. | Weak [J]: needs a new mark. |
| **Kiln** | Fires the glaze. | kiln (or "kil") | [S] Crowded: Kiln AI (open-source AI platform), Kiln CMS, Kiln version control (Fog Creek, now inactive), Kiln.fi (staking). | [J] kiln.* names likely held. | Low [J]. | Strong [J], but too crowded in software. |
| **Ember** | Embers kept alive. | EM-ber | [S] No backup app found. [J] Ember.js (major web framework) and the Ember mug make it very crowded. | [J] Taken. | Medium [J]: the nearest fire word to "blaze". | Weak [J]. |

Dropped after a quick look: **Pantry** ([S] Pantry is a JSON storage service for developers, too
close), **Hob** ([S] several unrelated apps, and the word means a cooktop to most people),
**Kindling** ([S] used by an Inductive Automation tool that reads backups), **Glazier**
([S] glass-industry software that has raised money; also still "Glaz-"), **Overglaze**
([S] no product, but still trades on "Glaze"), **Enamel** ([S] nothing found, [J] reads as
dental), **Cinder** ([J] OpenStack Cinder is a well-known block-storage service, a direct
storage clash), **Muffin Backup** ([S] no backup product found, [J] too cute for a tool that
looks after files).

## Verdict on "Glaze Backup"

**Not enough distance. Don't use it.**

- [S] The glaze.app product is **Glaze by Raycast**, an AI builder for Mac apps that became
  publicly available on 1 July 2026. Fast Company, Platformer, Product Hunt and others cover
  it, and it has its own app store. That makes it a prominent Mac software brand from a
  well-known company, in the same store and audience (technical Mac users).
- [S] Searching for "Glaze Backup" found no existing product, so the phrase itself is free.
  But [J] "Backup" is a generic word, so it adds little legal distance: the distinctive part
  would still be "Glaze", in the same class (software). Users searching for "Glaze" will find
  Raycast first, and anyone could reasonably assume a Raycast-made backup add-on.
- [J] "Glaze for Backblaze" is worse: it adds a second party's mark to the product name.

## Top 3

1. **Larder (recommended).** It is the calmest fit: a place where things are kept for later,
   which is what a backup is, without promising "safe forever". [S] Every conflict found is a
   small food or meal app, none in software tools or storage. It reads well as a CLI
   (`larder backup`, `larder restore`) and in the menu bar. The muffin and caramel palette
   survive. Check first: the trademark register in classes 9 and 42, and which of larder.app,
   larder.com, getlarder.com and the GitHub org can be had.
2. **Bakeup.** The most ownable name found ([S] no product, nearest is Bakup.io) and it keeps the
   muffin story whole. The downside [J] is that it's a pun: some will read it as a typo of
   "backup", and it's harder to search for. Good fallback if Larder is blocked.
3. **Hearth.** A warm, one-syllable nod to the fire in "Backblaze" without copying it. The
   downside [J] is a crowded word (Hearthstone and many home and finance products), and the
   .com is almost certainly taken, so it would need a compound domain.

Glost and Bisque keep the glaze story best but have pronunciation or meaning problems ("lost",
soup). Worth keeping in reserve rather than leading with.

## Sources (searched 2026-12-11)

- Glaze by Raycast: [Raycast blog, Introducing Glaze](https://raycast.com/blog/introducing-glaze),
  [Fast Company](https://fastcompany.com/91546499/glaze-turns-ai-prompts-into-custom-mac-apps-in-minutes),
  [Platformer](https://platformer.news/glaze-app-raycast-vibe-coding-review),
  [Product Hunt](https://www.producthunt.com/products/glaze-4)
- Larder apps: [App Store, Larder](https://apps.apple.com/au/app/larder/id1557517413),
  [Larder: Family Meal Planner](https://mwm.ai/apps/larder-meal-planner/6792101537),
  [Hovenly Larder](https://alternativeto.net/software/hovenly-larder/about/),
  [Larder on Product Hunt](https://www.producthunt.com/products/larder-eat-what-you-have)
- Hearth: [Hearth — Home Maintenance Tracker](https://apps.apple.com/app/id6759873999)
- Bakeup search, nearest match: [Bakup.io](https://www.alternativeto.net/software/bakup-io/about/)
- Glost: [Wikipedia, glost firing](https://www.Wikipedia.org/wiki/Glost_firing),
  [the "Glost" download page](https://idmaa.org/glost-download/)
- Bisque: [Software Bisque](https://www.wikiwand.com/en/articles/Software_Bisque)
- Stoke: [Stoke Video](https://apps.apple.com/app/id6752502426),
  [Stoke Level](https://apps.apple.com/us/app/stoke-level/id1482036286)
- Kiln: [Kiln on G2](https://www.g2.com/products/kiln/reviews),
  [Kiln on Tracxn](https://tracxn.com/d/companies/kiln/__YDuPl75uERqBqTaWpT5KIu027umrOgEIFNud-VG9PgU)
- Pantry: [Pantry on apis.io](https://apis.io/providers/pantry/)
- Kindling: [Inductive Automation forum](https://forum.inductiveautomation.com/t/kindling-8-3-backups/114753.md)
- Glazier: [Glazier on CB Insights](https://www.cbinsights.com/company/glazier)

## Availability check: Larder and Bakeup (2026-12-11)

Checked directly with DNS/whois, the GitHub, npm, crates.io and PyPI APIs, and the iTunes
Search API. Trademark lines come from a web search of Justia's USPTO mirror, not a live
USPTO, EUIPO or UK IPO search. Not legal clearance.

| Check | Larder | Bakeup |
|---|---|---|
| .com | Registered 1999, parked at Afternic (likely for sale, price unknown) | Registered 2000, live behind Cloudflare |
| .app | Registered (Cloudflare DNS), no site | Registered, "Project not found" page |
| .io / .dev | larder.io: **Larder, bookmarking for developers**; larder.dev: an AI dev tool | Both registered, no visible site |
| get… / …app.com | getlarder.com: recipe sharing (2025); larderapp.com: registered 2026 | getbakeup.com: baking lessons (Jul 2026); **bakeupapp.com free** |
| Free domains seen | larderbackup.com | bakeupapp.com, bakeupbackup.com |
| GitHub | `larder` org taken (2011, 3 repos) | `bakeup` free |
| npm / crates / PyPI | All taken (crates.io: an installer library, Nov 2026) | All free |
| App Store | ~12 iOS apps (food, budget); **Mac App Store: "Larder: simple bookmarking"** (Hello Code, updated Sep 2026) | One iOS app, BakeUp (Italian bakery ordering) |
| Trademark (US) | No live LARDER mark found in software; only a cancelled RAID THE LARDER (travel) | BAKEUP filings by Bakeup Beauty Inc. (cosmetics, 2022); BAKE' UP registered for bakery goods. None in software |

**Verdict.** Larder drops: an established Mac developer bookmarking app already uses the name
on the Mac App Store and larder.io, which is the same audience. Every package name is taken
too. Bakeup is much cleaner: free on GitHub, npm, crates and PyPI, no software trademark seen,
and only an Italian bakery app in the App Store. It has no short domain, though. The .com and
.app are both taken, so it would launch on something like bakeupapp.com or a non-.com.
Before committing, run a live USPTO/EUIPO search for BAKEUP in classes 9 and 42, and ask the
owners of bakeup.com and bakeup.app whether they would sell.
