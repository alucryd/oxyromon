// SPDX-License-Identifier: MIT OR Apache-2.0
// Included only in the benchmark's private reader build.
impl Reader {
    pub fn bench_counts(&self) -> (usize, u32, u32, u64) {
        let h = &self.header;
        (
            self.areas.len(),
            h.chunk_count,
            h.meta_len,
            h.meta_offset - h.index_offset - h.index_len,
        )
    }

    pub fn bench_records(&self) -> Vec<(u64, u64, u64)> {
        let mut spans = Vec::new();
        for area in &self.areas {
            for (record, pos) in area.records.iter().zip(area.starts.windows(2)) {
                if let Record::Store(id) = record {
                    spans.push((area.start + pos[0], area.start + pos[1], *id));
                }
            }
        }
        spans.sort_unstable();
        spans
    }
}

// Model a consecutive STORE run without emitting a new record kind. The
// previous ID for the following delta remains the last ID of the run.
// A run can cross files but ends at an area or a non-STORE record.
impl Reader {
    pub fn bench_runs(&self) -> (usize, usize, usize, usize) {
        let mut runs = 0;
        let mut longest = 0;
        let mut saved = 0;
        let varint = |n: u64| (64 - n.leading_zeros() as usize).div_ceil(7).max(1);
        for area in &self.areas {
            let mut i = 0;
            while i < area.records.len() {
                let Record::Store(id) = area.records[i] else {
                    i += 1;
                    continue;
                };
                let first = i;
                i += 1;
                // The kind byte and first ID delta cost the same. Every
                // subsequent delta (+1) is one byte plus the kind byte.
                let mut bytes = varint(area.starts[i] - area.starts[first]);
                while matches!(area.records.get(i), Some(Record::Store(next)) if *next == id + (i-first) as u64)
                {
                    bytes += 2 + varint(area.starts[i + 1] - area.starts[i]);
                    i += 1;
                }
                longest = longest.max(i - first);
                if i - first > 1 {
                    runs += 1;
                    saved += bytes
                        - varint(area.starts[i] - area.starts[first])
                        - varint((i - first) as u64);
                }
            }
        }
        // Unique v3 index body pages needed by a partial load, CRCs excluded.
        let mut pages = std::collections::HashSet::new();
        if let Some(uuid) = self.store_uuid() {
            let index = crate::Index::load(Path::new(".ore-store")).unwrap();
            assert_eq!(uuid, index.uuid);
            let groups = 56 + 13 * index.segments.len();
            let chunks = groups + 21 * index.groups.len();
            let mut touch = |at: usize, n: usize| pages.extend((at >> 16)..=((at + n - 1) >> 16));
            touch(0, groups);
            for id in self.store_ids(&uuid).unwrap() {
                let chunk = index.chunks[id as usize];
                assert_ne!(chunk.refs, 0);
                touch(chunks + 32 * id as usize, 32);
                touch(groups + 21 * chunk.group as usize, 21);
            }
        }
        (runs, longest, saved, pages.len())
    }
}
