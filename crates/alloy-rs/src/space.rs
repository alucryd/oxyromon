//! The free ranges of an image, for builders that keep files in place.

use std::collections::BTreeMap;

/// Free ranges, each start with its end.
pub(crate) struct Space(BTreeMap<u64, u64>);

impl Space {
    /// What `used` ranges leave free from `start` to `end`. They may overlap,
    /// as several files can share the same bytes.
    pub(crate) fn new(mut used: Vec<(u64, u64)>, mut start: u64, end: u64) -> Self {
        let mut free = BTreeMap::new();
        used.sort_unstable();
        for (offset, stop) in used {
            if start < offset {
                free.insert(start, offset);
            }
            start = start.max(stop);
        }
        if start < end {
            free.insert(start, end);
        }
        Self(free)
    }

    /// Take the `len` bytes at `offset`, if they are all free.
    pub(crate) fn take(&mut self, offset: u64, len: u64) -> bool {
        let Some((&start, &stop)) = self.0.range(..=offset).next_back() else {
            return false;
        };
        if offset + len > stop {
            return false;
        }
        self.0.remove(&start);
        if start < offset {
            self.0.insert(start, offset);
        }
        if offset + len < stop {
            self.0.insert(offset + len, stop);
        }
        true
    }

    /// Take `len` bytes on a multiple of `align`, from the smallest range
    /// with room for them, the first of those as small.
    pub(crate) fn fit(&mut self, len: u64, align: u64) -> Option<u64> {
        let (_, offset) = self
            .0
            .iter()
            .map(|(start, stop)| (start.next_multiple_of(align), stop))
            .filter(|(start, stop)| start + len <= **stop)
            .map(|(start, stop)| (stop - start, start))
            .min()?;
        self.take(offset, len).then_some(offset)
    }
}
