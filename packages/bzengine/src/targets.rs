//! Which upload target a batch goes to, and when targets are fetched. The whole policy is in
//! this file, so a change to what is known about the official cadence is a change here.
//!
//! **The official client (CONFIRMED from the machine 3 captures and the binary, docs/protocol/spec.md,
//! "When targets are fetched").**
//! * One `get_b1_upload_urls` (4 targets, on different pods) per pass, after the pass's
//!   `sync_host_info` and before its first batch. No refresh by time or batch count: one pass sent
//!   13 batches on one fetch, and a target took up to 5 batches.
//! * 4 upload thread slots, each with a primary target and a fallback. A slot keeps its target for
//!   the whole pass.
//! * A batch goes to its slot's primary. If that fails, **one** more attempt goes to the slot's
//!   fallback at once (no delay). If the fallback accepts, the slot's pair is swapped for the rest
//!   of the pass.
//! * If both fail, the batch is not retried in the pass: the pass makes one more fetch (without
//!   `sync_host_info`) and ends. The batch waits for the next pass.
//!
//! **Not known.** Which target is a slot's fallback (the simple rule "the next target on a
//! different pod" fits 3 of 9 passes), and which slot a batch uses (the official client has up to 4
//! batches in flight; Glaze sends one at a time). ASSUMED here: slot `n % 4` for batch number `n`,
//! and the fallback of slot `i` is the next target of the set that is on a different pod.
//!
//! A chunk's `bz_done` line names its target's cvt, so a batch is sealed for the target it goes to
//! ([`crate::upload::PreparedBatch::encode`]) and again for the fallback. The official client
//! rewrites the cvt in the fguid and in every `bz_done` line (no resealing); the bytes are the same.

use bzkit::live_client::UploadTarget;
use std::time::Instant;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TargetPolicy {
    /// `numberOfUrlsNeeded` in `get_b1_upload_urls`. CONFIRMED: the official client asks for 4.
    pub count: u32,
    /// Upload thread slots. CONFIRMED 4 officially; Glaze sends one batch at a time but keeps
    /// the slots, so its sequence of targets is the official one.
    pub slots: usize,
}

impl Default for TargetPolicy {
    fn default() -> Self {
        Self { count: 4, slots: 4 }
    }
}

impl TargetPolicy {
    #[must_use]
    pub fn sane(mut self) -> Self {
        self.count = self.count.max(1);
        self.slots = self.slots.max(1);
        self
    }
}

/// A slot's two targets.
#[derive(Clone, Debug)]
struct Slot {
    primary: UploadTarget,
    fallback: UploadTarget,
}

/// The slots of the pass, built from one fetch.
#[derive(Debug)]
pub struct TargetPool {
    policy: TargetPolicy,
    slots: Vec<Slot>,
    next: usize,
    fetches: usize,
    fetched_at: Option<Instant>,
}

/// The two targets a batch may use, in order, and the slot they belong to.
#[derive(Clone, Debug)]
pub struct Assignment {
    pub slot: usize,
    pub primary: UploadTarget,
    pub fallback: UploadTarget,
}

/// The host of a target's URL, without scheme, path or query (it is what a log may show).
#[must_use]
pub fn host_of(url: &str) -> &str {
    let rest = url.split_once("://").map_or(url, |(_, r)| r);
    rest.split(['/', '?', '#']).next().unwrap_or(rest)
}

impl TargetPool {
    #[must_use]
    pub fn new(policy: TargetPolicy) -> Self {
        Self {
            policy: policy.sane(),
            slots: Vec::new(),
            next: 0,
            fetches: 0,
            fetched_at: None,
        }
    }

    #[must_use]
    pub fn policy(&self) -> TargetPolicy {
        self.policy
    }

    /// Calls to `get_b1_upload_urls` so far.
    #[must_use]
    pub fn fetches(&self) -> usize {
        self.fetches
    }

    /// Seconds since the last fetch.
    #[must_use]
    pub fn age_secs(&self) -> Option<f64> {
        self.fetched_at.map(|t| t.elapsed().as_secs_f64())
    }

    /// Whether a set must be fetched before the next batch (the first one of the pass, or after
    /// the pass gave up on a batch).
    #[must_use]
    pub fn needs_fetch(&self) -> bool {
        self.slots.is_empty()
    }

    /// Count a fetch and install its set as the slots. Slot `i` has target `i` as primary and the
    /// next target with another URL as fallback (ASSUMED rule; with one pod, the same target).
    /// An empty set leaves the pool needing a fetch.
    pub fn install(&mut self, set: Vec<UploadTarget>) {
        self.fetches += 1;
        self.fetched_at = Some(Instant::now());
        self.next = 0;
        self.slots.clear();
        if set.is_empty() {
            return;
        }
        let n = set.len();
        for i in 0..self.policy.slots {
            let primary = set[i % n].clone();
            let fallback = (1..n)
                .map(|d| &set[(i + d) % n])
                .find(|t| t.url != primary.url)
                .unwrap_or(&primary)
                .clone();
            self.slots.push(Slot { primary, fallback });
        }
    }

    /// The slot for the next batch (round robin) and its two targets, or `None` when a fetch is due.
    pub fn assign(&mut self) -> Option<Assignment> {
        if self.slots.is_empty() {
            return None;
        }
        let slot = self.next % self.slots.len();
        self.next += 1;
        let s = &self.slots[slot];
        Some(Assignment {
            slot,
            primary: s.primary.clone(),
            fallback: s.fallback.clone(),
        })
    }

    /// The fallback accepted a batch the primary refused: the slot keeps the working target as its
    /// primary for the rest of the pass.
    pub fn swap(&mut self, slot: usize) {
        if let Some(s) = self.slots.get_mut(slot) {
            std::mem::swap(&mut s.primary, &mut s.fallback);
        }
    }

    /// Drop the set (both attempts of a batch failed): the next batch needs a new fetch.
    pub fn invalidate(&mut self) {
        self.slots.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(tag: &str, n: usize) -> Vec<UploadTarget> {
        (0..n)
            .map(|i| UploadTarget {
                cvt: format!("c000_v{tag}_t{i:04}"),
                url: format!("https://pod{tag}-{i}.example/path?x=1"),
            })
            .collect()
    }

    #[test]
    fn one_fetch_serves_the_whole_pass_round_robin_over_four_slots() {
        let mut pool = TargetPool::new(TargetPolicy::default());
        assert_eq!(pool.policy().count, 4);
        assert!(pool.needs_fetch());
        assert!(pool.assign().is_none());
        pool.install(set("a", 4));
        let slots: Vec<usize> = (0..10).map(|_| pool.assign().unwrap().slot).collect();
        assert_eq!(slots, vec![0, 1, 2, 3, 0, 1, 2, 3, 0, 1]);
        assert!(!pool.needs_fetch(), "no refresh by count or time");
        assert_eq!(pool.fetches(), 1);
    }

    #[test]
    fn a_slots_fallback_is_another_target_on_another_pod() {
        let mut pool = TargetPool::new(TargetPolicy::default());
        pool.install(set("a", 4));
        for _ in 0..4 {
            let a = pool.assign().unwrap();
            assert_ne!(a.primary.url, a.fallback.url);
        }
        // Targets on one pod: the fallback is the same target, so the second attempt still happens.
        let one = vec![UploadTarget {
            cvt: "c".into(),
            url: "https://one.example".into(),
        }];
        pool.install(one);
        let a = pool.assign().unwrap();
        assert_eq!(a.primary.url, a.fallback.url);
    }

    #[test]
    fn a_working_fallback_becomes_the_slots_primary() {
        let mut pool = TargetPool::new(TargetPolicy::default());
        pool.install(set("a", 4));
        let first = pool.assign().unwrap();
        pool.swap(first.slot);
        for _ in 0..3 {
            pool.assign();
        }
        let again = pool.assign().unwrap();
        assert_eq!(again.slot, first.slot);
        assert_eq!(again.primary.url, first.fallback.url);
        assert_eq!(again.fallback.url, first.primary.url);
    }

    #[test]
    fn giving_up_on_a_batch_drops_the_set_and_a_new_fetch_starts_over() {
        let mut pool = TargetPool::new(TargetPolicy::default());
        pool.install(set("old", 4));
        pool.assign();
        pool.invalidate();
        assert!(pool.needs_fetch());
        pool.install(set("new", 4));
        assert_eq!(pool.fetches(), 2);
        let a = pool.assign().unwrap();
        assert_eq!(a.slot, 0);
        assert!(a.primary.cvt.contains("vnew"));
    }

    #[test]
    fn an_empty_reply_leaves_the_pool_needing_a_fetch_and_hosts_hide_paths() {
        let mut pool = TargetPool::new(TargetPolicy::default());
        pool.install(Vec::new());
        assert!(pool.needs_fetch());
        assert_eq!(
            host_of("https://pod-1.example:8443/api/x?token=abc"),
            "pod-1.example:8443"
        );
        assert_eq!(host_of("pod-2.example"), "pod-2.example");
    }
}
