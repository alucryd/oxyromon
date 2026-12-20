// SPDX-License-Identifier: MIT OR Apache-2.0
// Included in reader.rs in a disposable build only. Both tag values are
// private to the experiment. No production reader accepts these objects.
mod experiment {
    use super::*;
    const FLAG: u32 = 1 << 31;
    const RUN: u8 = 255;
    const MAX_COUNT: u64 = 1 << 20;
    const MAX_RUN: u64 = 65536;

    fn bad() -> Error {
        corrupt("invalid experimental STORE run")
    }

    // Reject overlong integers, including excess bits in byte ten.
    fn number(input: &mut Cursor<'_>) -> Result<u64> {
        let mut n = 0;
        for shift in (0..64).step_by(7) {
            let b = input.u8()?;
            if shift == 63 && b > 1 || shift != 0 && b == 0 {
                return Err(bad());
            }
            n |= u64::from(b & 127) << shift;
            if b < 128 {
                return Ok(n);
            }
        }
        Err(bad())
    }

    // First pass collects IDs for one partial load. Second pass restores
    // ordinary records, keeping the delta after each run byte-identical.
    fn walk(
        bytes: &[u8],
        count: u64,
        mut store: impl FnMut(u64, u64, u64, u64, u64, &mut Vec<u8>) -> Result<()>,
    ) -> Result<Vec<u8>> {
        if count > MAX_COUNT {
            return Err(bad());
        }
        let mut input = Cursor::new(bytes);
        let mut output = Vec::new();
        let mut last = 0u64;
        let mut left = count;
        while left > 0 {
            let at = input.at;
            let kind = input.u8()?;
            let len = number(&mut input)?;
            if !(1..=RECORD_MAX).contains(&len) {
                return Err(bad());
            }
            if matches!(kind, KIND_STORE | RUN) {
                let delta = number(&mut input)?;
                let first = last.checked_add_signed(unzigzag(delta)).ok_or_else(bad)?;
                let n = if kind == RUN {
                    let n = number(&mut input)?;
                    if !(2..=MAX_RUN.min(len).min(left)).contains(&n) {
                        return Err(bad());
                    }
                    n
                } else {
                    1
                };
                last = first.checked_add(n - 1).ok_or_else(bad)?;
                store(first, n, len, delta, count - left, &mut output)?;
                left -= n;
            } else {
                match kind {
                    KIND_ZERO => {}
                    KIND_GENERATED => {
                        let size = match input.u8()? {
                            GEN_FILL => 1,
                            GEN_GC_WII_FILLER => SEED_BYTES,
                            GEN_XBOX_FILLER => STATE_BYTES,
                            _ => return Err(bad()),
                        };
                        input.take(size)?;
                    }
                    _ => return Err(bad()),
                }
                output.extend_from_slice(&bytes[at..input.at]);
                left -= 1;
            }
        }
        // Thin objects have no local groups.
        if number(&mut input)? != 0 || !input.is_empty() {
            return Err(bad());
        }
        output.push(0);
        Ok(output)
    }

    fn emit(out: &mut Vec<u8>, total: u64, delta: u64, n: u64) {
        out.push(if n == 1 { KIND_STORE } else { RUN });
        put_uvarint(out, total);
        put_uvarint(out, delta);
        if n != 1 {
            put_uvarint(out, n);
        }
    }

    fn restore(
        index: &Index,
        first: u64,
        n: u64,
        len: u64,
        delta: u64,
        out: &mut Vec<u8>,
    ) -> Result<()> {
        let mut left = len;
        for offset in 0..n {
            let chunk = index.chunk(first + offset).ok_or_else(bad)?;
            if chunk.refs == 0 || chunk.group == NOWHERE || chunk.len == 0 {
                return Err(bad());
            }
            left = left.checked_sub(chunk.len as u64).ok_or_else(bad)?;
            emit(
                out,
                chunk.len as u64,
                if offset == 0 { delta } else { zigzag(1) },
                1,
            );
        }
        if left != 0 {
            return Err(bad());
        }
        Ok(())
    }

    // Present an ordinary header and expanded record stream to the stock
    // parser. Metadata and optional file pages stay on disk.
    struct Expanded {
        prefix: Vec<u8>,
        shift: u64,
        file: File,
    }

    impl Source for Expanded {
        fn size(&self) -> std::io::Result<u64> {
            self.file
                .size()?
                .checked_add(self.shift)
                .ok_or_else(|| std::io::ErrorKind::InvalidData.into())
        }

        fn read_at(&self, buf: &mut [u8], offset: u64) -> std::io::Result<usize> {
            let n = (self.prefix.len() as u64)
                .saturating_sub(offset)
                .min(buf.len() as u64) as usize;
            if n > 0 {
                buf[..n].copy_from_slice(&self.prefix[offset as usize..][..n]);
            }
            if n < buf.len() {
                return Ok(n + self
                    .file
                    .read_at(&mut buf[n..], offset + n as u64 - self.shift)?);
            }
            Ok(n)
        }
    }

    impl Reader {
        pub fn open_runs(path: &Path) -> Result<Self> {
            let file = File::open(path)?;
            let mut raw = [0; HEADER_LEN];
            read_exact_at(&file, &mut raw, 0)?;
            let flags = u32::from_be_bytes(raw[8..12].try_into().unwrap());
            if flags & FLAG == 0 {
                return Err(bad());
            }
            raw[8..12].copy_from_slice(&(flags & !FLAG).to_be_bytes());
            let mut h = Header::read(&raw)?;
            if h.flags_required & REQ_LIBRARY == 0
                || h.index_offset != HEADER_LEN as u64
                || h.index_len > META_MAX
                || h.header_len as usize != HEADER_LEN
                || h.meta_offset < h.index_offset + h.index_len
                || h.meta_offset > file.size()?
            {
                return Err(bad());
            }
            let mut packed = vec![0; h.index_len as usize];
            read_exact_at(&file, &mut packed, h.index_offset)?;
            if crc32c::crc32c(&packed) != h.index_crc {
                return Err(bad());
            }
            let mut ids = Vec::new();
            let count = u64::from(h.chunk_count);
            walk(&packed, count, |first, n, _, _, _, _| {
                ids.extend((0..n).map(|k| first + k));
                Ok(())
            })?;
            ids.sort_unstable();
            ids.dedup();
            let dir = find_store(path).ok_or_else(bad)?;
            let index = Arc::new(Index::load_for(&dir, &ids)?);
            drop(ids);
            let mut inside = vec![false; count as usize + 1];
            let expanded = walk(&packed, count, |first, n, len, delta, at, out| {
                restore(&index, first, n, len, delta, out)?;
                inside[at as usize + 1..(at + n) as usize].fill(true);
                Ok(())
            })?;
            let shift = (expanded.len() as u64)
                .checked_sub(h.index_len)
                .ok_or_else(bad)?;
            h.meta_offset = h.meta_offset.checked_add(shift).ok_or_else(bad)?;
            h.index_len = expanded.len() as u64;
            h.index_crc = crc32c::crc32c(&expanded);
            let mut prefix = h.write().to_vec();
            prefix.extend_from_slice(&expanded);
            drop(expanded);
            let mut reader = Self::inspect_source(
                Arc::new(Expanded {
                    prefix,
                    shift,
                    file,
                }),
                0,
            )?;
            let mut end = 0;
            for area in &reader.areas {
                end += area.records.len();
                if inside[end] {
                    return Err(bad());
                }
            }
            reader.attach_found_store(path, Some(&index), 0)?;
            reader.finish_open(0, false);
            Ok(reader)
        }

        // For trusted, freshly generated cartridge fixtures only.
        pub fn pack_runs(
            &self,
            path: &Path,
            boundaries: &HashSet<u64>,
            mut seen: HashSet<u64>,
        ) -> Result<()> {
            let mut packed = Vec::new();
            let mut last = 0;
            let mut sizes = Vec::new();
            let mut hit = 0;
            let mut jump = 0;
            let mut limits = 0;
            let mut areas = 0;
            let mut generated = 0;
            let mut file_breaks = 0;
            let mut crossed = 0;
            for area in &self.areas {
                let mut i = 0;
                while i < area.records.len() {
                    let len = area.starts[i + 1] - area.starts[i];
                    let id = match &area.records[i] {
                        Record::Store(id) => *id,
                        other => {
                            packed.push(if matches!(other, Record::Zero) {
                                KIND_ZERO
                            } else {
                                KIND_GENERATED
                            });
                            put_uvarint(&mut packed, len);
                            match other {
                                Record::Zero => {}
                                Record::Fill(b) => packed.extend_from_slice(&[GEN_FILL, *b]),
                                _ => return Err(bad()),
                            }
                            i += 1;
                            continue;
                        }
                    };
                    let start = i;
                    loop {
                        seen.insert(id + (i - start) as u64);
                        i += 1;
                        let n = (i - start) as u64;
                        let boundary = boundaries.contains(&(area.start + area.starts[i]));
                        match area.records.get(i) {
                            None => areas += 1,
                            Some(Record::Store(next)) if *next != id + n => {
                                if seen.contains(next) {
                                    hit += 1;
                                } else {
                                    jump += 1;
                                }
                            }
                            Some(Record::Store(_))
                                if n == MAX_RUN
                                    || area.starts[i + 1] - area.starts[start] > RECORD_MAX =>
                            {
                                limits += 1
                            }
                            Some(Record::Store(_)) => {
                                crossed += usize::from(boundary);
                                continue;
                            }
                            _ => generated += 1,
                        }
                        file_breaks += usize::from(boundary);
                        emit(
                            &mut packed,
                            area.starts[i] - area.starts[start],
                            zigzag(id as i64 - last as i64),
                            n,
                        );
                        sizes.push(n);
                        last = id + n - 1;
                        break;
                    }
                }
            }
            packed.push(0);
            let mut h = self.header.clone();
            let old = h.index_len;
            let tail = h.index_offset + old;
            let mut rest = vec![0; (self.file_size - tail) as usize];
            read_exact_at(&*self.file, &mut rest, tail)?;
            h.flags_required |= FLAG;
            h.index_len = packed.len() as u64;
            h.meta_offset -= old - h.index_len;
            h.index_crc = crc32c::crc32c(&packed);
            let mut out = File::create(path)?;
            out.write_all(&h.write())?;
            out.write_all(&packed)?;
            out.write_all(&rest)?;
            drop(out);
            assert!(matches!(Self::open(path), Err(Error::Unsupported(_))));
            let other = Self::open_runs(path)?;
            let mut original = vec![0; old as usize];
            read_exact_at(&*self.file, &mut original, h.index_offset)?;
            let mut decoded = vec![0; old as usize];
            read_exact_at(&*other.file, &mut decoded, h.index_offset)?;
            assert!(original == decoded);
            assert_eq!(self.indexed_tree()?, other.indexed_tree()?);
            assert_eq!(
                self.store_ids(&self.store_uuid().unwrap()),
                other.store_ids(&self.store_uuid().unwrap())
            );
            let (_, _, model, pages) = self.bench_runs();
            assert!(old - h.index_len <= model as u64);
            assert_eq!(hit + jump + limits + areas + generated, sizes.len());
            sizes.sort_unstable();
            let singletons = sizes.partition_point(|&n| n == 1);
            println!(
                "{old} {} {model} {pages} {} {singletons} {} {} {} {hit} {jump} {limits} {areas} {generated} {file_breaks} {crossed}",
                h.index_len,
                sizes.iter().sum::<u64>(),
                sizes.len() - singletons,
                sizes[(sizes.len() * 95).div_ceil(100) - 1],
                sizes.last().unwrap()
            );
            Ok(())
        }

        pub fn check_runs() {
            let noop = |_, _, _, _, _, _: &mut Vec<u8>| Ok(());
            for (data, count) in [
                (vec![RUN, 2, 0, 0, 0], 2),    // zero
                (vec![RUN, 2, 0, 1, 0], 2),    // singleton
                (vec![RUN, 1, 0, 2, 0], 2),    // count exceeds bytes
                (vec![RUN, 3, 0, 3, 0], 2),    // count exceeds records
                (vec![RUN, 2, 1, 2, 0], 2),    // negative ID
                (vec![RUN, 2, 0, 2, 0, 0], 2), // trailing data
                (vec![RUN, 2, 0, 2, 0], MAX_COUNT + 1),
                (vec![RUN, 2, 0, 130, 0, 0], 2), // noncanonical
                (vec![RUN, 2, 0, 128], 2),       // truncated
            ] {
                assert!(walk(&data, count, noop).is_err());
            }
            let mut too_long = vec![];
            emit(&mut too_long, RECORD_MAX + 1, 0, 2);
            too_long.push(0);
            assert!(walk(&too_long, 2, noop).is_err());
            let mut big = vec![];
            emit(&mut big, MAX_RUN + 1, 0, MAX_RUN + 1);
            big.push(0);
            assert!(walk(&big, MAX_RUN + 1, noop).is_err());
            let mut overflow = vec![];
            emit(&mut overflow, 1, zigzag(i64::MAX), 1);
            emit(&mut overflow, 3, zigzag(i64::MAX), 3);
            overflow.push(0);
            assert!(walk(&overflow, 4, noop).is_err());

            let dir = Path::new(".ore-store");
            let mut index = Index::load_for(dir, &[0, 1]).unwrap();
            let sum = u64::from(index.chunks[0].len) + u64::from(index.chunks[1].len);
            let check = |idx: &Index, len| restore(idx, 0, 2, len, 0, &mut Vec::new());
            check(&index, sum).unwrap();
            assert!(check(&index, sum - 1).is_err());
            assert!(check(&index, sum + 1).is_err());
            assert!(check(&Index::load_for(dir, &[0]).unwrap(), sum).is_err());
            index.chunks[1].refs = 0;
            assert!(check(&index, sum).is_err());
            index.chunks[1].refs = 1;
            index.chunks[1].group = NOWHERE;
            assert!(check(&index, sum).is_err());
        }
    }
}
