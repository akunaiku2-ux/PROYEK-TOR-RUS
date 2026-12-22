//! Compact 2-bit piece map encoder (BAB 7.4).
//!
//! Four states fit in two bits, so 1024 pieces need 256 bytes. The first piece occupies the
//! lowest two bits of each byte, so piece `i` sits at byte `i / 4`, shift `(i % 4) * 2`.

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
#[repr(u8)]
pub enum PieceState {
    /// Not present and not requested.
    Missing = 0b00,
    /// Needed soon: the stream window or a seek target.
    Priority = 0b01,
    /// Partially received or in flight.
    Downloading = 0b10,
    /// Verified against its hash.
    Complete = 0b11,
}

/// A packed piece map.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PieceMap {
    piece_count: usize,
    bytes: Vec<u8>,
}

impl PieceMap {
    /// A map with every piece `Missing`.
    pub fn new(piece_count: usize) -> Self {
        Self {
            piece_count,
            bytes: vec![0; piece_count.div_ceil(4)],
        }
    }

    pub fn piece_count(&self) -> usize {
        self.piece_count
    }

    pub fn as_bytes(&self) -> &[u8] {
        &self.bytes
    }

    pub fn set(&mut self, index: usize, state: PieceState) {
        if index >= self.piece_count {
            return;
        }
        let shift = (index % 4) * 2;
        let byte = &mut self.bytes[index / 4];
        *byte = (*byte & !(0b11 << shift)) | ((state as u8) << shift);
    }

    pub fn get(&self, index: usize) -> Option<PieceState> {
        if index >= self.piece_count {
            return None;
        }
        let v = (self.bytes[index / 4] >> ((index % 4) * 2)) & 0b11;
        Some(match v {
            0b00 => PieceState::Missing,
            0b01 => PieceState::Priority,
            0b10 => PieceState::Downloading,
            _ => PieceState::Complete,
        })
    }

    /// Number of `Complete` pieces.
    pub fn complete_count(&self) -> usize {
        (0..self.piece_count)
            .filter(|&i| self.get(i) == Some(PieceState::Complete))
            .count()
    }
}

/// Downsample a map to at most `max_buckets` cells, pessimistically (BAB 7.4):
/// a bucket is `Complete` only when every piece in it is complete; otherwise `Downloading` if any
/// piece is downloading; otherwise `Priority` if any piece is wanted by the player; else `Missing`.
///
/// Returns one `PieceState` per bucket. When `piece_count <= max_buckets` this is the identity.
pub fn downsample(map: &PieceMap, max_buckets: usize) -> Vec<PieceState> {
    let n = map.piece_count();
    if max_buckets == 0 || n == 0 {
        return Vec::new();
    }
    let buckets = n.min(max_buckets);
    let mut out = Vec::with_capacity(buckets);
    for b in 0..buckets {
        let start = b * n / buckets;
        let end = (b + 1) * n / buckets;
        let mut all_complete = true;
        let mut any_downloading = false;
        let mut any_priority = false;
        for i in start..end {
            match map.get(i).unwrap_or(PieceState::Missing) {
                PieceState::Complete => {}
                PieceState::Downloading => {
                    all_complete = false;
                    any_downloading = true;
                }
                PieceState::Priority => {
                    all_complete = false;
                    any_priority = true;
                }
                PieceState::Missing => all_complete = false,
            }
        }
        out.push(if all_complete {
            PieceState::Complete
        } else if any_downloading {
            PieceState::Downloading
        } else if any_priority {
            PieceState::Priority
        } else {
            PieceState::Missing
        });
    }
    out
}

/// Build a map from a verified bitmask (MSB first, the ledger format) plus optional
/// `Priority` and `Downloading` hints.
pub fn from_bitmask(
    piece_count: usize,
    verified_bitmask: &[u8],
    priority: &[usize],
    downloading: &[usize],
) -> PieceMap {
    let mut map = PieceMap::new(piece_count);
    for i in 0..piece_count {
        let bit = verified_bitmask
            .get(i / 8)
            .map(|b| (b >> (7 - (i % 8))) & 1 == 1)
            .unwrap_or(false);
        if bit {
            map.set(i, PieceState::Complete);
        }
    }
    for &i in downloading {
        if map.get(i) == Some(PieceState::Missing) {
            map.set(i, PieceState::Downloading);
        }
    }
    for &i in priority {
        if map.get(i) == Some(PieceState::Missing) {
            map.set(i, PieceState::Priority);
        }
    }
    map
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_bits_per_piece_packing() {
        let mut m = PieceMap::new(5);
        m.set(0, PieceState::Complete);
        m.set(1, PieceState::Priority);
        m.set(2, PieceState::Downloading);
        m.set(4, PieceState::Complete);
        assert_eq!(m.get(0), Some(PieceState::Complete));
        assert_eq!(m.get(1), Some(PieceState::Priority));
        assert_eq!(m.get(2), Some(PieceState::Downloading));
        assert_eq!(m.get(3), Some(PieceState::Missing));
        assert_eq!(m.get(4), Some(PieceState::Complete));
        assert_eq!(m.get(5), None);
        assert_eq!(m.as_bytes().len(), 2);
    }

    #[test]
    fn one_thousand_twenty_four_pieces_fit_in_256_bytes() {
        let m = PieceMap::new(1024);
        assert_eq!(m.as_bytes().len(), 256);
    }

    #[test]
    fn set_overwrites_previous_state() {
        let mut m = PieceMap::new(4);
        m.set(2, PieceState::Complete);
        m.set(2, PieceState::Missing);
        assert_eq!(m.get(2), Some(PieceState::Missing));
        assert_eq!(m.complete_count(), 0);
    }

    #[test]
    fn downsample_is_identity_when_small_enough() {
        let mut m = PieceMap::new(3);
        m.set(1, PieceState::Complete);
        assert_eq!(
            downsample(&m, 512),
            vec![
                PieceState::Missing,
                PieceState::Complete,
                PieceState::Missing
            ]
        );
    }

    #[test]
    fn downsample_is_pessimistic_for_complete() {
        // 30 000 pieces, all complete except one in the middle of the first bucket.
        let n = 30_000;
        let mut m = PieceMap::new(n);
        for i in 0..n {
            m.set(i, PieceState::Complete);
        }
        m.set(10, PieceState::Missing);
        let d = downsample(&m, 512);
        assert_eq!(d.len(), 512);
        assert_ne!(
            d[0],
            PieceState::Complete,
            "one hole must make the bucket incomplete"
        );
        assert!(d[1..].iter().all(|s| *s == PieceState::Complete));
    }

    #[test]
    fn downsample_priority_only_when_nothing_downloads() {
        let mut m = PieceMap::new(4);
        m.set(0, PieceState::Priority);
        m.set(3, PieceState::Downloading);
        let d = downsample(&m, 2);
        assert_eq!(d, vec![PieceState::Priority, PieceState::Downloading]);
    }

    #[test]
    fn bitmask_is_msb_first() {
        let m = from_bitmask(10, &[0b1000_0001, 0b0100_0000], &[], &[]);
        assert_eq!(m.get(0), Some(PieceState::Complete));
        assert_eq!(m.get(7), Some(PieceState::Complete));
        assert_eq!(m.get(9), Some(PieceState::Complete));
        assert_eq!(m.get(1), Some(PieceState::Missing));
        assert_eq!(m.complete_count(), 3);
    }

    #[test]
    fn hints_do_not_override_complete() {
        let m = from_bitmask(2, &[0b1000_0000], &[0], &[0, 1]);
        assert_eq!(m.get(0), Some(PieceState::Complete));
        assert_eq!(m.get(1), Some(PieceState::Downloading));
    }
}
