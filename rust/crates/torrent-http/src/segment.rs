//! Segment plan and work-stealing table (BAB 9.3). Pure logic, no I/O.

/// Smallest segment worth a connection.
pub const MIN_SEGMENT_BYTES: u64 = 1 << 20;
/// A running segment is split only when at least this much is left.
pub const MIN_SPLIT_BYTES: u64 = 2 << 20;
/// Upper bound on parallel connections.
pub const MAX_CONNECTIONS: usize = 16;

/// Inclusive byte range `[start, end]`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Segment {
    pub start: u64,
    pub end: u64,
}

/// Split `total` bytes into at most `connections` segments (1..=16), each at least 1 MiB.
pub fn plan(total: u64, connections: usize) -> Vec<Segment> {
    if total == 0 {
        return Vec::new();
    }
    let by_size = usize::try_from(total / MIN_SEGMENT_BYTES)
        .unwrap_or(usize::MAX)
        .max(1);
    let n = connections.clamp(1, MAX_CONNECTIONS).min(by_size);
    let base = total / n as u64;
    let mut out = Vec::with_capacity(n);
    let mut start = 0u64;
    for i in 0..n {
        let end = if i + 1 == n {
            total - 1
        } else {
            start + base - 1
        };
        out.push(Segment { start, end });
        start = end + 1;
    }
    out
}

/// One slot as kept for pause and resume. `next` is the first byte still to fetch. `next > end`
/// means the slot is finished.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Saved {
    pub start: u64,
    pub end: u64,
    pub next: u64,
}

/// Whether saved slots cover `[0, total)` exactly once, and each `next` lies inside its slot.
pub fn is_consistent(saved: &[Saved], total: u64) -> bool {
    if total == 0 || saved.is_empty() {
        return false;
    }
    let mut sorted = saved.to_vec();
    sorted.sort_by_key(|s| s.start);
    let mut expect = 0u64;
    for s in &sorted {
        if s.start != expect || s.end < s.start || s.next < s.start {
            return false;
        }
        if s.next > s.end.saturating_add(1) {
            return false;
        }
        expect = s.end.saturating_add(1);
    }
    expect == total
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    Unclaimed,
    Running,
    Done,
}

#[derive(Debug, Clone, Copy)]
struct Work {
    /// First byte this slot was created for. Used to check that slots partition the file.
    start: u64,
    /// Next byte to fetch.
    next: u64,
    /// Current inclusive end. Shrinks when a worker steals the tail.
    end: u64,
    state: State,
}

/// Shared table of segments. Callers hold it behind a mutex and never across an `.await`.
#[derive(Debug)]
pub struct Table {
    work: Vec<Work>,
}

impl Table {
    pub fn new(plan: &[Segment]) -> Self {
        Self {
            work: plan
                .iter()
                .map(|s| Work {
                    start: s.start,
                    next: s.start,
                    end: s.end,
                    state: State::Unclaimed,
                })
                .collect(),
        }
    }

    /// Give a worker a segment: an unclaimed one first. Otherwise steal half of the largest
    /// running remainder, if it is at least [`MIN_SPLIT_BYTES`]. Returns the slot index.
    pub fn claim(&mut self) -> Option<usize> {
        if let Some(i) = self.work.iter().position(|w| w.state == State::Unclaimed) {
            self.work[i].state = State::Running;
            return Some(i);
        }
        let victim = self
            .work
            .iter()
            .enumerate()
            .filter(|(_, w)| w.state == State::Running && w.next <= w.end)
            .max_by_key(|(_, w)| w.end - w.next + 1)
            .map(|(i, _)| i)?;
        let remaining = self.work[victim].end - self.work[victim].next + 1;
        if remaining < MIN_SPLIT_BYTES {
            return None;
        }
        let mid = self.work[victim].next + remaining / 2;
        let old_end = self.work[victim].end;
        self.work[victim].end = mid - 1;
        self.work.push(Work {
            start: mid,
            next: mid,
            end: old_end,
            state: State::Running,
        });
        Some(self.work.len() - 1)
    }

    /// `(next, end)` of a slot. `next > end` means nothing is left.
    pub fn span(&self, slot: usize) -> (u64, u64) {
        (self.work[slot].next, self.work[slot].end)
    }

    /// Record progress. Never moves backwards.
    pub fn advance(&mut self, slot: usize, next: u64) {
        self.work[slot].next = self.work[slot].next.max(next);
    }

    pub fn finish(&mut self, slot: usize) {
        self.work[slot].state = State::Done;
    }

    /// Whether every byte has been handed to a finished slot.
    pub fn all_done(&self) -> bool {
        self.work
            .iter()
            .all(|w| w.state == State::Done || w.next > w.end)
    }

    /// Number of slots, including those created by stealing.
    pub fn slots(&self) -> usize {
        self.work.len()
    }

    /// `(start, end)` of every slot, for checks.
    pub fn ranges(&self) -> Vec<(u64, u64)> {
        self.work.iter().map(|w| (w.start, w.end)).collect()
    }

    /// Every slot with its progress, for pause and resume.
    pub fn snapshot(&self) -> Vec<Saved> {
        self.work
            .iter()
            .map(|w| Saved {
                start: w.start,
                end: w.end,
                next: w.next,
            })
            .collect()
    }

    /// Rebuilds a table from [`Table::snapshot`]. Finished slots stay finished. The others are
    /// unclaimed and continue from `next`.
    pub fn restore(saved: &[Saved]) -> Self {
        Self {
            work: saved
                .iter()
                .map(|s| Work {
                    start: s.start,
                    next: s.next,
                    end: s.end,
                    state: if s.next > s.end {
                        State::Done
                    } else {
                        State::Unclaimed
                    },
                })
                .collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIB: u64 = 1 << 20;

    #[test]
    fn snapshot_restore_continues_where_it_stopped() {
        let total = 8 * MIB;
        let mut table = Table::new(&plan(total, 2));
        let slot = table.claim().unwrap();
        table.advance(slot, 2 * MIB);
        let saved = table.snapshot();
        assert!(is_consistent(&saved, total));
        let mut resumed = Table::restore(&saved);
        assert!(!resumed.all_done());
        let first = resumed.claim().unwrap();
        assert_eq!(resumed.span(first), (2 * MIB, 4 * MIB - 1));
        let second = resumed.claim().unwrap();
        assert_eq!(resumed.span(second), (4 * MIB, 8 * MIB - 1));
        for slot in [first, second] {
            let (_, end) = resumed.span(slot);
            resumed.advance(slot, end + 1);
            resumed.finish(slot);
        }
        assert!(resumed.all_done());
    }

    #[test]
    fn consistency_rejects_gaps_and_overlaps() {
        let slot = |start, end, next| Saved { start, end, next };
        assert!(!is_consistent(&[slot(0, 9, 0)], 20));
        assert!(!is_consistent(&[slot(0, 9, 0), slot(5, 19, 5)], 20));
        assert!(is_consistent(&[slot(0, 9, 10), slot(10, 19, 12)], 20));
        assert!(!is_consistent(&[slot(0, 9, 11), slot(10, 19, 10)], 20));
    }

    #[test]
    fn plan_covers_the_file_exactly() {
        let segs = plan(10 * MIB, 4);
        assert_eq!(segs.len(), 4);
        assert_eq!(segs[0].start, 0);
        assert_eq!(segs.last().unwrap().end, 10 * MIB - 1);
        for pair in segs.windows(2) {
            assert_eq!(pair[0].end + 1, pair[1].start);
        }
    }

    #[test]
    fn small_files_get_fewer_segments() {
        assert_eq!(plan(3 * MIB, 16).len(), 3);
        assert_eq!(plan(MIB + MIB / 2, 8).len(), 1);
        assert!(plan(0, 4).is_empty());
    }

    #[test]
    fn coverage_stays_exact_under_stealing() {
        let total = 10 * MIB;
        let mut table = Table::new(&plan(total, 2));
        let first = table.claim().expect("first");
        let second = table.claim().expect("second");
        assert_ne!(first, second);

        // Simulate progress: each running slot advances 1 MiB per round, then one steal attempt.
        for _ in 0..8 {
            for slot in 0..table.slots() {
                let (next, end) = table.span(slot);
                if next <= end {
                    table.advance(slot, (next + MIB).min(end + 1));
                }
            }
            let _ = table.claim();
        }
        assert!(table.slots() > 2, "stealing must have created new slots");

        for slot in 0..table.slots() {
            table.finish(slot);
        }
        assert!(table.all_done());

        // The slots partition [0, total): sorted, no gaps, no overlaps.
        let mut ranges = table.ranges();
        ranges.sort();
        let mut expect = 0u64;
        for (start, end) in ranges {
            assert_eq!(start, expect, "gap or overlap");
            expect = end + 1;
        }
        assert_eq!(expect, total);
    }

    #[test]
    fn nothing_is_stolen_below_the_split_threshold() {
        let mut table = Table::new(&[Segment { start: 0, end: MIB }]);
        assert_eq!(table.claim(), Some(0));
        assert_eq!(table.claim(), None);
    }
}
