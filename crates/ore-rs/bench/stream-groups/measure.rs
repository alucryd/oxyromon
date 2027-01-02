// SPDX-License-Identifier: GPL-3.0-or-later
use ore_rs::{Options, READ_AHEAD_OFF, Reader, Source, StoreFiles, SwitchKeys};
use rustix::time::{ClockId, clock_gettime};
use std::fs::{self, File};
use std::io;
use std::path::Path;
use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering::Relaxed},
};
use std::time::{Duration, Instant};

#[derive(Default)]
struct Stats {
    bytes: AtomicU64,
    calls: AtomicU64,
    delay: AtomicU64,
}

struct Counted(File, Arc<Stats>);

impl Source for Counted {
    fn size(&self) -> io::Result<u64> {
        self.0.size()
    }
    fn read_at(&self, bytes: &mut [u8], offset: u64) -> io::Result<usize> {
        let delay = self.1.delay.load(Relaxed);
        if delay != 0 {
            std::thread::sleep(Duration::from_micros(delay));
        }
        let n = Source::read_at(&self.0, bytes, offset)?;
        self.1.bytes.fetch_add(n as u64, Relaxed);
        self.1.calls.fetch_add(1, Relaxed);
        Ok(n)
    }
}

struct Store(Arc<Stats>);
impl StoreFiles for Store {
    fn open(&self, name: &str) -> io::Result<Arc<dyn Source>> {
        Ok(Arc::new(Counted(
            File::open(Path::new(".ore-store").join(name))?,
            self.0.clone(),
        )))
    }
}

fn size(path: &Path) -> u64 {
    if path.is_file() {
        return path.metadata().unwrap().len();
    }
    fs::read_dir(path)
        .unwrap()
        .map(|e| size(&e.unwrap().path()))
        .sum()
}

fn make(payload: &str, thin: bool) {
    let mut blob = vec![0; 64 << 20];
    blake3::Hasher::new().finalize_xof().fill(&mut blob);
    if payload == "mixed" {
        for block in blob.chunks_mut(16384) {
            block[4096..].fill(0);
        }
    }
    // Use fixed, stored tables so the hash regeneration policy never varies.
    let img = test_support::switch::program_nsp(&[("main", b"exe")], &[("blob", &blob)]).img;
    let input = Path::new("source.nsp");
    fs::write(input, &img).unwrap();
    let options = Options {
        switch_keys: Some(
            SwitchKeys::parse(test_support::switch::KEYS, false)
                .unwrap()
                .into(),
        ),
        ..Default::default()
    };
    let output = Path::new("game.ore");
    let store = Path::new(".ore-store");
    if thin {
        ore_rs::create_store(store, &Default::default()).unwrap();
        ore_rs::compress_to_store(input, output, store, &options, &[], &mut |_| {}).unwrap();
        let initial = size(store) + size(output);
        let copy = Path::new("copy.ore");
        ore_rs::compress_to_store(input, copy, store, &options, &[], &mut |_| {}).unwrap();
        println!(
            "{initial} {}",
            size(store) + size(output) + size(copy) - initial
        );
    } else {
        ore_rs::compress(input, output, &options, &[], &mut |_| {}).unwrap();
        println!("{} 0", size(output));
    }
    let mut r = Reader::open(output).unwrap();
    assert_eq!(
        r.details().group_size,
        std::env::var("BENCH_KIB").unwrap().parse::<u64>().unwrap() * 1024
    );
    let mut buf = vec![0; img.len()];
    r.read_at(0, &mut buf).unwrap();
    assert!(img == buf);
}

fn requests(trace: &str, size: usize) -> Vec<(usize, usize)> {
    let mut seed = 12345678u64;
    let mut next = || {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
        (seed >> 32) as usize
    };
    match trace {
        "sequential" => (0..size)
            .step_by(65536)
            .map(|p| (p, 65536.min(size - p)))
            .collect(),
        "random" => (0..1024)
            .map(|_| (next() % (size / 4096) * 4096, 4096))
            .collect(),
        "local" => (0..1024)
            .map(|_| ((1 << 20) + next() % 1024 * 4096, 4096))
            .collect(),
        // Models, not emulator captures. Read the opening region and then
        // small scattered assets, or jump between short sequential bursts.
        "boot" => (0..32)
            .map(|i| (i * 65536, 65536))
            .chain((0..128).map(|_| (next() % (size / 16384) * 16384, 16384)))
            .collect(),
        "seek" => (0..64)
            .flat_map(|_| {
                let start = next() % (size / 262144) * 262144;
                (0..4).map(move |i| (start + i * 65536, 65536))
            })
            .collect(),
        _ => panic!("unknown trace"),
    }
}

fn cpu_ms() -> f64 {
    let t = clock_gettime(ClockId::ProcessCPUTime);
    t.tv_sec as f64 * 1e3 + t.tv_nsec as f64 / 1e6
}

fn main() {
    let args: Vec<_> = std::env::args().collect();
    if args[1] == "make" {
        return make(&args[2], args[3] == "thin");
    }
    let stats = Arc::new(Stats::default());
    let file = Counted(File::open("game.ore").unwrap(), stats.clone());
    let store = (args[2] == "thin").then(|| Arc::new(Store(stats.clone())) as Arc<dyn StoreFiles>);
    let cache = args[3].parse::<usize>().unwrap() << 20;
    let ahead = match args[4].parse().unwrap() {
        0 => READ_AHEAD_OFF,
        n => n,
    };
    let mut reader = Reader::open_source(Arc::new(file), store, cache, ahead, false).unwrap();
    let img = fs::read("source.nsp").unwrap();
    let trace = requests(&args[1], img.len());
    let requested = trace.iter().map(|(_, n)| n).sum::<usize>();
    let mut lat = Vec::with_capacity(trace.len());
    let mut buf = vec![0; 65536];
    stats.bytes.store(0, Relaxed);
    stats.calls.store(0, Relaxed);
    stats.delay.store(args[5].parse().unwrap(), Relaxed);
    let start = Instant::now();
    let cpu = cpu_ms();
    for (p, n) in trace {
        let t = Instant::now();
        reader.read_at(p as u64, &mut buf[..n]).unwrap();
        lat.push(t.elapsed().as_nanos());
        assert!(buf[..n] == img[p..p + n]);
    }
    let wall = start.elapsed().as_secs_f64() * 1e3;
    let cpu = cpu_ms() - cpu;
    let bytes = stats.bytes.load(Relaxed);
    let calls = stats.calls.load(Relaxed);
    let decodes = reader.group_decodes();
    let rate = requested as f64 / 1048576.0 / (wall / 1000.0);
    lat.sort_unstable();
    let percentile = |pct: usize| lat[(lat.len() * pct).div_ceil(100) - 1] as f64 / 1e3;
    println!(
        "{wall:.3} {cpu:.3} {requested} {rate:.2} {bytes} {calls} {decodes} {} {} {}",
        percentile(50),
        percentile(95),
        percentile(99)
    );
}
