# SPDX-License-Identifier: GPL-3.0-or-later
"""#534. Measure application writes and growth for thin ORE alloy builds on Linux."""
import argparse
import hashlib
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import tomllib

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent / 'reuse'))
import run as reuse

REV = 'd6e5d45'
STORE = 'index copy new_groups envelopes folded headers parity footers'


def instrument(src):
    """Count successful writes in the archived sources only, failing on source drift."""
    ore = src / 'crates/ore-rs'
    names = STORE.split()
    with (ore / 'src/lib.rs').open('a') as f:
        f.write('\n#[allow(non_upper_case_globals)] pub mod costs {\n'
                'use std::sync::atomic::{AtomicU64, Ordering::Relaxed};\n')
        for name in names + ['syncs']:
            f.write(f'pub static {name}: AtomicU64 = AtomicU64::new(0);\n')
        f.write('pub fn report() {\n')
        for name in names:
            f.write('print!(" {}", ' + name + '.load(Relaxed));\n')
        f.write('}}\n')

    def replace(file, needle, replacement):
        path = ore / 'src' / file
        text = path.read_text()
        assert text.count(needle) == 1, needle
        path.write_text(text.replace(needle, replacement))

    def count(file, needle, **counts):
        edits = [f'crate::costs::{key}.fetch_add(({value}) as u64, std::sync::atomic::Ordering::Relaxed);'
                 for key, value in counts.items()]
        replace(file, needle, '\n'.join([needle, *edits]))

    writer = 'store/write.rs'
    replace(writer, 'fold: true,', 'fold: std::env::var_os("BENCH_NO_FOLD").is_none(),')
    count(writer, 'file.write_all(stored)?;', new_groups='stored.len()', envelopes='envelope.len()')
    count(writer, 'file.write_all(&bytes)?;', folded='bytes.len()')
    count(writer, 'file.write_all(&segment_header(&self.index.uuid, number))?;', headers='SEGMENT_HEADER')
    count('parity.rs', 'out.write_all(&table)?;\n    out.write_all(&layout.trailer())?;', parity='layout.parity * layout.shard',
          footers='layout.footer_len() - layout.parity * layout.shard')
    count('store.rs', 'file.write_all(&bytes)?;', index='bytes.len() * usize::from(name == INDEX)',
          copy='bytes.len() * usize::from(name == COPY)')
    for file in ['store.rs', writer]:
        count(file, 'file.sync_all()?;', syncs=1)
    count('writer.rs', 'file.into_inner().map_err(|e| e.into_error())?.sync_all()?;', syncs=1)
    shutil.copy(HERE / 'cost.rs', ore / 'examples')
    reuse.compile_examples(src, ['cost'])


def seed_store(src, folder, cards):
    folder.mkdir()
    for i, card in enumerate(cards):
        subprocess.run([src / 'write', card, f'seed{i}.ore', 'thin'], cwd=folder,
                       stdout=subprocess.DEVNULL, check=True)


def manifest(card):
    files = {}
    for line in card.with_suffix('.files').read_text().splitlines():
        offset, size, digest, path = line.split('\t')
        files[path] = (int(offset), int(size), digest)
    return files


def check_ds(src, base, expected, case):
    original = base.read_bytes()
    files = manifest(base)
    first, second = 'data/f00001', 'data/f00002'
    if case == 'move':
        subprocess.run([src / 'inspect', 'manifest', expected[0]], check=True)
        moved = manifest(expected[0])
        for old, new in [(first, second), (second, first)]:
            assert files[old][1:] == moved[new][1:]
            assert files[old][0] != moved[new][0]
    else:
        for i, card in enumerate(expected):
            want = bytearray(original)
            if case != 'unchanged':
                want[files[first][0] + i * 65536] ^= 1
            assert card.read_bytes() == want


def trials(src, seed, case, ext, jobs):
    before, indexes = reuse.store_bytes(seed)
    segments = reuse.segments(seed)
    last = (seed / '.ore-store' / f'segment-{max(segments):06}.ores').stat().st_size
    args = [path for job in jobs for path in job]
    fields = f'us commit_us syncs temp thin thin_writes {STORE} wchar write_bytes cancelled rss_kib'
    with tempfile.TemporaryDirectory(dir=seed.parent) as refs:
        expected = [Path(refs) / f'out{i}.{ext}' for i in range(len(jobs))]
        for mode in ['rebuild', 'direct']:
            for strategy in (['each', 'batch'] if len(jobs) > 1 else ['each']):
                for fold in [True, False]:
                    with tempfile.TemporaryDirectory(dir=seed.parent) as tmp:
                        folder = Path(tmp)
                        subprocess.run(['cp', '-a', '--reflink=auto', str(seed) + '/.', folder], check=True)
                        cmd = ['env', '-u', 'BENCH_NO_FOLD'] if fold else ['env', 'BENCH_NO_FOLD=1']
                        row = reuse.measure(folder, [*cmd, src / 'cost', mode, strategy, ext, *args], fields)
                        after, _ = reuse.store_bytes(folder)
                        writes = sum(row[k] for k in STORE.split())
                        assert row['wchar'] == row['temp'] + row['thin_writes'] + writes, row
                        assert row['index'] == row['copy']
                        assert fold or not row['folded']
                        if not expected[0].exists():
                            for path in expected:
                                (folder / path.name).rename(path)
                            if ext == 'nds':
                                check_ds(src, jobs[0][1], expected, case)
                        subprocess.run([src / 'cost', 'verify', *expected], cwd=folder, check=True)
                        yield dict(seed=seed.name, seed_bytes=before, index_pair=indexes,
                                   last_segment=last, case=case, outputs=len(jobs), mode=mode,
                                   commit=strategy, fold=int(fold), segments=len(reuse.segments(folder)),
                                   store_growth=after-before, store_writes=writes, **row)


def undubs(recipes, cards):
    jobs = []
    for recipe in recipes:
        job = [recipe.resolve()]
        for item in tomllib.loads(recipe.read_text())['inputs']:
            path = cards / (item['name'] + '.3ds')
            if path.parent != cards:
                raise ValueError('expected a card name without directories')
            with path.open('rb') as f:
                if hashlib.file_digest(f, 'sha1').hexdigest() != item['sha1']:
                    raise ValueError(f'wrong input card {len(job)}')
            job.append(path)
        jobs.append(job)
    return jobs


def synthetic(src, work):
    base = work / 'base.nds'
    large = work / 'large.3ds'
    for card, case in [(base, 'nds'), (large, 'large')]:
        subprocess.run([src / 'inspect', 'fixture', card, case, 'base'], check=True)
    data = base.read_bytes()
    header = ('version = 1\nname = "Test"\nplatform = "nds"\n[[inputs]]\n'
              f'sha1 = "{hashlib.sha1(data).hexdigest()}"\n')

    def recipe(name, **replacements):
        path = work / f'{name}.toml'
        ops = ''
        if replacements:
            (work / name).mkdir()
        for key, payload in replacements.items():
            (work / name / key).write_bytes(payload)
            ops += f'[[ops]]\nreplace = "data/{key}"\nfile = "{key}"\n'
        path.write_text(header + ops)
        return path, base

    files = manifest(base)

    def payload(name):
        start, size, _ = files['data/' + name]
        return data[start:start + size]

    unchanged = recipe('unchanged')
    # A same-card "take" can reuse both original offsets. Force physical relocation.
    move = recipe('move', f00001=payload('f00002'), f00002=payload('f00001'))
    edits = []
    for i in range(8):
        voice = bytearray(payload('f00001'))
        voice[i * 65536] ^= 1
        edits.append(recipe(f'edit{i}', f00001=voice))

    # A third seed with the same large index but a last segment over the fold limit.
    filler = work / 'filler.nds'
    job = recipe('noise', f00001=hashlib.shake_256(b'filler').digest(6 << 20))
    with tempfile.TemporaryDirectory(dir=work) as tmp:
        subprocess.run([src / 'write', filler, 'filler.ore', 'rebuild', *job],
                       cwd=tmp, stdout=subprocess.DEVNULL, check=True)

    for name, cards in [('small', [base]), ('dense', [large, base]), ('wide', [large, base, filler])]:
        seed = work / name
        seed_store(src, seed, cards)
        for case, jobs in [('unchanged', [unchanged]), ('move', [move]), ('edit', edits[:1]),
                           ('series', edits)]:
            yield from trials(src, seed, case, 'nds', jobs)


def results(work, args):
    reuse.build(work, REV, tools=True)
    src = work / REV
    instrument(src)
    yield from synthetic(src, work)
    if args.recipe:
        jobs = undubs(args.recipe, args.cards.resolve())
        seed = work / 'cards'
        seed_store(src, seed, list(dict.fromkeys(card for job in jobs for card in job[1:])))
        yield from trials(src, seed, 'undub', '3ds', jobs)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--cards', type=Path, help='directory of decrypted 3DS input cards')
    parser.add_argument('--recipe', type=Path, action='append', default=[])
    args = parser.parse_args()
    if args.recipe and not args.cards:
        parser.error('--recipe requires --cards')
    with tempfile.TemporaryDirectory() as tmp:
        reuse.report(results(Path(tmp).resolve(), args))
