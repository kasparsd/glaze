# How much data do Backblaze Personal Backup customers store?

Source: Backblaze's internal "Histogram of B1 Backup Size", dated **2021-06-24**,
posted publicly by Brian Wilson (`u/brianwski`, author of the Personal Backup client).
Mirror: <https://f004.backblazeb2.com/file/doggies/histograms/2021_histogram_of_backblaze_personal_backup_sizes.gif>
(original: <https://i.imgur.com/GiHhrDo.gif>). "B1" is Backblaze's internal name for
Personal Backup. The chart counts backups (one per computer licence), not accounts.

Short answer: **the typical customer stores very little and a thin tail stores most of
the bytes.** Half of all backups are under about 0.15 TB. Four in five are under 1 TB.
About 2% are over 10 TB, and that 2% holds roughly 40–50% of all stored data.

## How the chart is built

- 21,500 × 782 px GIF. The x-axis is backup size in TB in 0.1 TB bins from 0.0 to
  100 TB. Above 100 TB only sizes with at least one backup are shown. The last bin is
  1,680 TB: the largest single backup was **1.6 PB**, on a flat-rate licence.
- Each bar is labelled with its share of customers to two decimals. From about
  10 TB up, many bins are empty. From about 15 TB up, labels round to 0.00%.
- **Bin convention, checked.** Adding bins up to and including the one labelled *X*
  gives the share at or below *X* TB. That reproduces both figures Brian quoted from
  this chart: 70.28% under 500 GB and 80.29% under 1 TB
  ([comment](https://www.reddit.com/r/backblaze/comments/rin961/_/hp0ewgj/)). So the bin
  boundaries are accurate to about ±0.05 TB.

## Cumulative distribution

Read off the chart, bins 0.0–10.0 TB summed (two-decimal rounding errors add up to
about ±0.3 points by 10 TB):

| Backup size | Share of customers at or below |
|---|---|
| ≤ 0.0 TB (under ~50 GB) | 32.6% |
| ≤ 0.1 TB | 47.3% |
| ≤ 0.2 TB | 56.0% |
| ≤ 0.5 TB | 70.3% |
| ≤ 1.0 TB | 80.3% |
| ≤ 1.4 TB (Brian's break-even) | 83.8% |
| ≤ 2 TB | 87.5% |
| ≤ 3 TB | 91.0% |
| ≤ 4 TB | 93.2% |
| ≤ 5 TB | 94.6% |
| ≤ 7 TB | 96.3% |
| ≤ 10 TB | 97.7% |
| > 10 TB | ~2.3% |

- **Median:** about 0.1–0.2 TB. A third of all backups fit in the lowest bin.
- **Mean:** Brian puts the average at about 1.2–1.4 TB. Elsewhere he puts break-even
  at 1.3–1.5 TB, at storage costs of about $0.005/GB/month. The mean is roughly ten
  times the median.
- **Where the bytes are.** Customers at or below 10 TB account for only about
  0.72 TB per customer, weighting each bin by its label. With a mean of 1.2–1.4 TB,
  the ~2.3% above 10 TB hold **about 40–50% of all data**. The 80% at or below 1 TB
  hold about 0.17 TB per customer, which is only **~12–14% of the data**.

## Pricing check (Dec 2026)

- **B2:** $6.95/TB/month pay-as-you-go. It was $6.00 until March 2026, and $5 when
  this chart was made
  ([Backblaze pricing](https://www.backblaze.com/cloud-storage/pricing)).
- **Personal Backup:** last known price $9/month or $99/year (about $8.25/month).
  **Unverified for 2026.** Check backblaze.com before quoting it.
- Break-even between the two, on that unverified price, is about **1.2–1.3 TB**. Per
  this chart, about 82% of customers would pay less storing the same bytes on B2. The
  median customer would pay about $1/month.

## What this means for Glaze

1. **Over a Backblaze account, Glaze earns nothing per byte, so size doesn't limit the
   market.** The addressable market is the Personal Backup install base. Glaze adds
   value with Linux, open code and better restores, not price. The adverse-selection
   risk recorded in [engine-design.md](../approach/engine-design.md) ("No Linux client")
   is real, though. The users who want an alternative client most, such as Linux,
   NAS and homelab users, are disproportionately in the >10 TB tail that Backblaze
   loses money on. If Glaze pulls that tail onto flat-rate licences, Backblaze has a
   reason to block it. Keep Glaze compliant with the official client's limits (one
   computer per licence, no network shares) for that destination.
2. **A Glaze server or own-bucket destination works for most users only with per-TB
   pricing.** A 1 TB plan covers 80% of users. A 2 TB plan covers 87%. Paying per TB
   on B2 or similar is cheaper than any flat fee for the majority. A hosted Glaze
   service must **not** offer unlimited storage. Backblaze can only carry the 1.6 PB
   customer because millions of 100 GB customers pay the average. A new entrant
   offering unlimited storage would attract mostly the tail.
3. **The heavy tail is the self-hosting audience.** At 10 TB on B2, storage costs about
   $70/month against a flat ~$9. Those users will either stay on Personal Backup
   (Glaze over a Backblaze account) or run a Glaze server on their own disks. Neither
   is a paying hosted market.
4. **Engine sizing.** Design and benchmark for the median case (under 200 GB, where
   first backup and full restore must feel quick). Prove correctness at 10–100 TB:
   about 2% of users, but about half the bytes, and the users who will file the bug
   reports. Single backups in the hundreds of terabytes exist and must not crash the
   client, even if they are slow.

## Caveats

- **Five years old.** Brian notes the share under 1 TB used to be about 98% and keeps
  falling as data grows. Expect the 2026 median and tail to be larger. Treat these
  figures as a lower bound on sizes.
- Only active Backblaze Personal customers are counted, and they chose an unlimited
  product. A per-TB product would attract a different mix.
- Byte counts only. The chart says nothing about file counts or version history,
  which drive scan and index cost more than size does.
- Percentages are as printed. Summed rounding errors are about ±0.3 points by 10 TB.
  The 40–50% share for the tail is an estimate from bin labels and Brian's mean, not
  a measured figure.

## Appendix: raw bin values, 0.0–10.0 TB (% of customers)

```
0.0 32.59  0.1 14.75  0.2 8.68  0.3 6.73  0.4 4.26  0.5 3.27  0.6 2.89  0.7 2.44
0.8 2.06   0.9 1.49   1.0 1.13  1.1 1.10  1.2 0.83  1.3 0.93  1.4 0.69  1.5 0.73
1.6 0.68   1.7 0.63   1.8 0.64  1.9 0.48  2.0 0.49  2.1 0.44  2.2 0.46  2.3 0.39
2.4 0.33   2.5 0.35   2.6 0.32  2.7 0.35  2.8 0.31  2.9 0.26  3.0 0.27  3.1 0.26
3.2 0.27   3.3 0.21   3.4 0.22  3.5 0.21  3.6 0.21  3.7 0.23  3.8 0.18  3.9 0.19
4.0 0.20   4.1 0.16   4.2 0.17  4.3 0.14  4.4 0.15  4.5 0.16  4.6 0.12  4.7 0.15
4.8 0.12   4.9 0.12   5.0 0.13  5.1 0.10  5.2 0.12  5.3 0.10  5.4 0.10  5.5 0.12
5.6 0.09   5.7 0.10   5.8 0.09  5.9 0.09  6.0 0.10  6.1 0.07  6.2 0.09  6.3 0.07
6.4 0.07   6.5 0.08   6.6 0.07  6.7 0.07  6.8 0.07  6.9 0.06  7.0 0.07  7.1 0.06
7.2 0.06   7.3 0.06   7.4 0.06  7.5 0.06  7.6 0.05  7.7 0.06  7.8 0.06  7.9 0.05
8.0 0.06   8.1 0.05   8.2 0.04  8.3 0.05  8.4 0.05  8.5 0.05  8.6 0.05  8.7 0.04
8.8 0.04   8.9 0.04   9.0 0.05  9.1 0.04  9.2 0.03  9.3 0.04  9.4 0.03  9.5 0.04
9.6 0.03   9.7 0.03   9.8 0.04  9.9 0.03  10.0 0.05
```
