# Supporter licenses

> **Draft for the website.** It describes how licenses work today, in the buyer's words.
> Lines marked **Open** need a decision before launch; the internal plan is
> [docs/approach/licensing.md](../approach/licensing.md). Keep this page in step with the
> apps and the license server when either changes.

Glaze is free and open source, and it works fully without a license. A supporter license pays
for its development and removes the "Unregistered" note in Settings. It doesn't switch anything
on, and nothing stops working when it ends.

Glaze is made by Psss.

## Plans

| Plan | Price | Covers |
|---|---|---|
| Personal | $9 a year | One person's computer |
| Family | $18 a year | Up to 6 computers in one household |

The number of computers is a promise, not a limit: Glaze doesn't count computers or ask anyone
to activate them.

**Open:** prices in US dollars only, or also in euros.

## Paying

You pay on a checkout page run by Stripe, which sells the license on our behalf as the merchant
of record. Stripe charges your card, works out and pays sales tax or VAT for your country, and
sends your receipts. Your card details go to Stripe only; we never see them.

A license is a yearly subscription. It renews each year until you cancel. To cancel, change your
card or get past receipts, choose **Manage Subscription…** in Glaze › Settings › License, or open
my.psss.app/manage and enter your email address. We email you a link to Stripe's billing page.

**Open:** confirm Stripe's approval for Managed Payments; whether renewal is automatic or a
yearly reminder; the refund policy (for example, a full refund within 30 days, no questions).

## Your license

Right after paying you see your license on the thank-you page, with an **Add to Glaze** button,
and we email it to you. It is one long word of letters and digits that starts with `PSS1`. To add
it by hand, paste it in Glaze › Settings › License.

The license contains:

- the name you gave at checkout,
- the email address you paid with,
- the plan and number of computers,
- which apps it covers,
- the day it's paid through,
- an id, and the time it was issued.

Glaze shows the email address in Settings › License, because it's what you use to find your
license again or manage the subscription.

**Keep your license private.** Anyone who has it can read your name and email address. That's
deliberate: share it with your household, not on the internet.

### Lost your license?

Open my.psss.app/recover (or **Find My License…** in Glaze) and enter the email address you paid
with. We email every license bought with that address. The page answers the same way whether or
not we have one, so it can't be used to check someone else's address.

## How Glaze checks a license

- **On your computer, without the internet.** Our server signs every license with a private key
  that never leaves it. Glaze has the matching public key built in and checks the signature, so
  it knows a license is genuine, and unchanged, without asking anyone.
- **Around your renewal,** from two weeks before the day it's paid through (and for up to 90 days
  after it), Glaze sends the license to my.psss.app about once a day and gets back a newer one if
  there is one: after a yearly renewal, a plan change or a change of name. That's how renewals arrive
  without you pasting anything. **Check License** in Settings does the same on demand. If our
  server can't be reached, Glaze keeps the license it has.

That check sends the license and the ids of the signing keys Glaze trusts, and nothing else: no computer name, no device id, no list of
files and no usage data.

## When a license ends

If you cancel or a payment fails, the license stays valid through the day it's paid for, then
for 30 more days. After that Glaze shows "Unregistered" again. Your backups, restores and
settings are not affected, then or ever.

## What we keep

To issue and renew licenses, our license server keeps:

- your name and email address,
- the plan, number of computers and apps covered,
- the day it's paid through, and whether the subscription is active,
- Stripe's customer and subscription ids, to match renewals to your license,
- when we emailed you a license or a billing link, to limit how often that can happen.

It runs on Cloudflare and stores this in a database in Western Europe. Billing links are
single-use and stored only as a hash. We don't sell or share any of it, and we use your address
only for licenses, receipts and billing.

**Open:** how long we keep a license's details after it ends; how to ask for them to be deleted;
what Cloudflare's request logs record (we exclude query strings) and how long they're kept; the
privacy notice's legal wording and the seller's legal details.

## Contact

hello@psss.app
