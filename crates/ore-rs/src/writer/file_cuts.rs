// SPDX-License-Identifier: GPL-3.0-or-later
//! File boundaries in the dump, independent of the areas that reconstruct it.

use super::*;

/// At most 32 MiB of offsets per dump, enough for two million extents.
/// Beyond that, drop file hints together. Reconstruction never depends on them.
const MAX_ENDS: usize = 1 << 22;

#[derive(Default)]
pub(super) struct FileCuts {
    ends: Vec<u64>,
    pub(super) over: bool,
    pub(super) listing: listing::Listing,
}

impl FileCuts {
    pub(super) fn bound(&mut self, at: u64) {
        if self.ends.len() == MAX_ENDS {
            self.ends = Vec::new();
            self.over = true;
            self.listing.discard();
        }
        if !self.over {
            self.ends.push(at);
        }
    }

    /// The caller checks the extent against its containing file system.
    pub(super) fn extent(&mut self, start: u64, len: u64) {
        if len > 0 {
            self.bound(start);
            self.bound(start + len);
        }
    }

    pub(super) fn sort(&mut self) {
        self.ends.sort_unstable();
        self.ends.dedup();
    }

    /// The boundaries strictly inside one area. Overlapping files contribute
    /// both ends, even when one lies entirely inside another.
    pub(super) fn inside(&self, start: u64, end: u64) -> &[u64] {
        let first = self.ends.partition_point(|&at| at <= start);
        let rest = &self.ends[first..];
        &rest[..rest.partition_point(|&at| at < end)]
    }

    /// Read and transform whole windows, then cut their plaintext. Count the
    /// segmenter's blocks from each file's start so a move cannot change
    /// which runs of repeated bytes it finds. A window ends on one of those
    /// blocks or at a cut. Only the segmenter finishes at a cut, never a group.
    pub(super) fn write(
        &self,
        start: u64,
        len: u64,
        encoder: &mut Encoder<'_>,
        buf: &mut [u8],
        mut read: impl FnMut(u64, &mut [u8]) -> Result<()>,
        progress: &mut dyn FnMut(u64),
    ) -> Result<()> {
        assert!(buf.len() >= BLOCK as usize);
        let end = start + len;
        let mut cuts = self.inside(start, end);
        let mut segmenter = Segmenter::without_padding(0);
        let mut from = start;
        let mut origin = start;
        while from < end {
            let mut to = from + (end - from).min(buf.len() as u64);
            let count = cuts.partition_point(|&at| at <= to);
            let (here, rest) = cuts.split_at(count);
            cuts = rest;
            if to < end {
                let last = here.last().copied().unwrap_or(origin);
                to -= (to - last) % BLOCK;
            }
            let window = &mut buf[..(to - from) as usize];
            read(from, window)?;
            let mut at = from;
            let mut emit = |run: Run| encoder.push(run);
            for &cut in here {
                segmenter.feed(
                    &window[(at - from) as usize..(cut - from) as usize],
                    at - origin,
                    None,
                    &mut emit,
                );
                segmenter.finish(&mut emit);
                origin = cut;
                at = cut;
            }
            segmenter.feed(
                &window[(at - from) as usize..],
                at - origin,
                None,
                &mut emit,
            );
            encoder.flush(false)?;
            progress(to - from);
            from = to;
        }
        segmenter.finish(&mut |run| encoder.push(run));
        Ok(())
    }
}

/// Fill the gaps between transformed ranges with raw areas. A malformed
/// layout with overlapping transforms is safer stored entirely raw.
pub(super) fn tile<T>(size: u64, mut ranges: Vec<(u64, u64, T)>) -> Vec<(u64, u64, Option<T>)> {
    ranges.sort_unstable_by_key(|r| r.0);
    let mut areas = Vec::new();
    let mut at = 0;
    for (start, len, transform) in ranges {
        if start < at || start > size || len == 0 || len > size - start {
            return vec![(0, size, None)];
        }
        if start > at {
            areas.push((at, start - at, None));
        }
        areas.push((start, len, Some(transform)));
        at = start + len;
    }
    if at < size {
        areas.push((at, size - at, None));
    }
    areas
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_ends_of_overlapping_files_survive() {
        let mut cuts = FileCuts::default();
        for (start, len) in [(30, 10), (35, 10), (32, 1), (35, 10), (44, 0)] {
            cuts.extent(start, len);
        }
        cuts.sort();
        assert_eq!(cuts.inside(20, 50), [30, 32, 33, 35, 40, 45]);
        assert_eq!(cuts.inside(30, 40), [32, 33, 35]);
    }

    #[test]
    fn a_layout_is_either_whole_or_raw() {
        assert_eq!(
            tile(100, vec![(30, 5, 2), (20, 10, 1)]),
            [
                (0, 20, None),
                (20, 10, Some(1)),
                (30, 5, Some(2)),
                (35, 65, None)
            ]
        );
        for other in [(21, 3, 2), (30, u64::MAX, 2), (101, 2, 2), (30, 0, 2)] {
            assert_eq!(tile(100, vec![(20, 10, 1), other]), [(0, 100, None)]);
        }
    }

    #[test]
    fn exceeding_the_offset_limit_drops_all_hints() {
        let mut cuts = FileCuts {
            ends: vec![0; MAX_ENDS],
            ..Default::default()
        };
        cuts.extent(42, 3);
        assert!(cuts.over && cuts.ends.is_empty());
    }
}
