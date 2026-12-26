//! Benchmarks for Guardian Shield, without dependencies.
//!
//! Every benchmark file is a plain program (`harness = false`) that builds a [`Suite`], adds cases and calls
//! [`Suite::finish`]. For each case it reports the median time, how steady that was, and what the allocator was asked for:
//! calls, bytes and the most that was held at once. Time is noisy, allocations are exact, so both are compared against a
//! saved run. Install [`Counting`] as the global allocator of the program to get the memory numbers.
//!
//! ```text
//! cargo bench -p guardian-secrets                          # run, print
//! cargo bench -p guardian-secrets -- --save before         # keep the numbers as "before"
//! cargo bench -p guardian-secrets -- --compare before      # run again, and show the difference
//! cargo bench -p guardian-secrets -- scan --quick          # only cases with "scan" in the name, shorter
//! ```

mod alloc;
pub mod data;
pub mod memory;

pub use alloc::{Counting, Usage, measure};
pub use std::hint::black_box;

use std::{
    collections::BTreeMap,
    fmt::Write as _,
    fs,
    path::PathBuf,
    process::exit,
    time::{Duration, Instant},
};

/// A run of one case: what it took, per call of the function.
#[derive(Clone, Debug, PartialEq)]
pub struct Result {
    pub name: String,
    pub median: f64,
    pub min: f64,
    /// Median absolute deviation, as a part of the median.
    pub noise: f64,
    pub usage: Usage,
    /// Bytes that one call goes through, for a speed in MB/s.
    pub bytes: Option<u64>,
}

struct Options {
    filter: Vec<String>,
    budget: Duration,
    save: Option<String>,
    compare: Option<String>,
    /// Percent. A case that is slower, or allocates more, than this fails the run.
    fail_above: Option<f64>,
    list: bool,
}

impl Options {
    fn read() -> Self {
        let mut o = Self { filter: vec![], budget: Duration::from_millis(800), save: None, compare: None, fail_above: None, list: false };
        let mut args = std::env::args().skip(1);
        while let Some(a) = args.next() {
            let mut value = |what: &str| args.next().unwrap_or_else(|| usage(&format!("{a} needs {what}")));
            match a.as_str() {
                "--bench" | "--nocapture" => {}
                "--quick" => o.budget = Duration::from_millis(150),
                "--long" => o.budget = Duration::from_secs(4),
                "--list" => o.list = true,
                "--save" => o.save = Some(value("a name")),
                "--compare" => o.compare = Some(value("a name")),
                "--fail-above" => o.fail_above = Some(value("a percentage").parse().unwrap_or_else(|_| usage("not a number"))),
                f if f.starts_with('-') => usage(&format!("unknown option {f}")),
                f => o.filter.push(f.to_owned()),
            }
        }
        o
    }
}

fn usage(why: &str) -> ! {
    eprintln!(
        "{why}\nusage: cargo bench -p <crate> -- [filter...] [--quick|--long] [--save NAME] [--compare NAME] [--fail-above PERCENT] [--list]"
    );
    exit(2)
}

pub struct Suite {
    name: String,
    options: Options,
    results: Vec<Result>,
}

impl Suite {
    pub fn new(name: &str) -> Self {
        let options = Options::read();
        if !options.list {
            println!("\n{name}");
        }
        Self { name: name.to_owned(), options, results: Vec::new() }
    }

    /// A whole file of benchmarks may use an expensive fixture, which is then built only if a case of it is going to run.
    pub fn wants(&self, name: &str) -> bool {
        self.options.filter.is_empty() || self.options.filter.iter().any(|f| name.contains(f.as_str()))
    }

    /// Times `f`. Whatever it returns is kept from being optimised away.
    pub fn bench<T>(&mut self, name: &str, mut f: impl FnMut() -> T) {
        if !self.selected(name) {
            return;
        }
        self.run(name, None, |n| {
            let start = Instant::now();
            for _ in 0..n {
                black_box(f());
            }
            start.elapsed()
        });
        // The memory numbers come from one more call.
        self.measure_last(|| black_box(f()));
    }

    /// Like [`Self::bench`], for something that goes through `bytes` bytes, so the speed is shown as well.
    pub fn bench_bytes<T>(&mut self, name: &str, bytes: u64, f: impl FnMut() -> T) {
        self.bench(name, f);
        if let Some(r) = self.results.last_mut().filter(|r| r.name == name) {
            r.bytes = Some(bytes);
        }
    }

    /// For work that uses up its input: `setup` makes one, outside of the time, and `run` is timed.
    pub fn bench_batched<I, T>(&mut self, name: &str, mut setup: impl FnMut() -> I, mut run: impl FnMut(I) -> T) {
        if !self.selected(name) {
            return;
        }
        // At most a few inputs wait at once, since they may be large.
        self.run(name, None, |n| {
            let mut total = Duration::ZERO;
            let mut left = n;
            while left > 0 {
                let batch = left.min(16);
                let inputs: Vec<I> = (0..batch).map(|_| setup()).collect();
                let start = Instant::now();
                for i in inputs {
                    black_box(run(i));
                }
                total += start.elapsed();
                left -= batch;
            }
            total
        });
        let input = setup();
        let (out, usage) = measure(|| run(input));
        black_box(out);
        if let Some(r) = self.results.last_mut().filter(|r| r.name == name) {
            r.usage = usage;
        }
    }

    /// Whether to run a case. With `--list` it only names it.
    fn selected(&self, name: &str) -> bool {
        if !self.wants(name) {
            return false;
        }
        if self.options.list {
            println!("{}/{name}", self.name);
        }
        !self.options.list
    }

    fn measure_last<T>(&mut self, f: impl FnOnce() -> T) {
        if let Some(r) = self.results.last_mut() {
            r.usage = measure(f).1;
        }
    }

    /// Finds how often to call per sample, then takes the samples.
    fn run(&mut self, name: &str, bytes: Option<u64>, mut timed: impl FnMut(u64) -> Duration) {
        // Warm up: caches, branch predictors, lazily built statics, and the first allocation of every buffer.
        let first = timed(1);
        let warm = Instant::now();
        let mut once = first;
        while warm.elapsed() < self.options.budget / 8 {
            once = timed(1);
        }
        let samples = 30u64;
        let per_sample = self.options.budget.as_secs_f64() / samples as f64;
        let n = (per_sample / once.as_secs_f64().max(1e-9)).floor().max(1.0) as u64;
        // One call that takes long gets fewer samples, but never fewer than 5.
        let samples = if once.as_secs_f64() > per_sample {
            (self.options.budget.as_secs_f64() / once.as_secs_f64()).ceil().clamp(5.0, 30.0) as u64
        } else {
            samples
        };
        let mut each: Vec<f64> = (0..samples).map(|_| timed(n).as_secs_f64() * 1e9 / n as f64).collect();
        each.sort_by(f64::total_cmp);
        let median = each[each.len() / 2];
        let mut deviations: Vec<f64> = each.iter().map(|t| (t - median).abs()).collect();
        deviations.sort_by(f64::total_cmp);
        let result = Result {
            name: name.to_owned(),
            median,
            min: each[0],
            noise: deviations[deviations.len() / 2] / median.max(1e-9),
            usage: Usage::default(),
            bytes,
        };
        self.results.push(result);
    }

    /// Prints the table, compares and saves as asked. Exits with 1 if a case failed the `--fail-above` check.
    pub fn finish(self) {
        if self.options.list {
            return;
        }
        let before = self.options.compare.as_deref().map(|label| {
            let path = file(&self.name, label);
            load(&path).unwrap_or_else(|| {
                eprintln!("no saved run {label:?} for {} ({})", self.name, path.display());
                exit(2)
            })
        });
        let width = self.results.iter().map(|r| r.name.len()).max().unwrap_or(0).max(4);
        let mut out = String::new();
        let _ = writeln!(
            out,
            "  {:<width$}  {:>10}  {:>10}  {:>6}  {:>9}  {:>10}  {:>10}  {:>10}",
            "case", "median", "min", "noise", "speed", "allocs", "bytes", "peak"
        );
        let mut failed = Vec::new();
        for r in &self.results {
            let speed = r.bytes.map_or(String::new(), |b| format!("{:.0} MB/s", b as f64 / r.median * 1e3));
            let _ = writeln!(
                out,
                "  {:<width$}  {:>10}  {:>10}  {:>5.1}%  {:>9}  {:>10}  {:>10}  {:>10}",
                r.name,
                time(r.median),
                time(r.min),
                r.noise * 100.0,
                speed,
                r.usage.calls,
                size(r.usage.bytes),
                size(r.usage.peak),
            );
            let Some(old) = before.as_ref().and_then(|b| b.get(&r.name)) else { continue };
            // Other work on the machine slows a run down, and the fastest call less than the typical one. So of the
            // two changes in time the smaller counts.
            let (by_median, by_min) = (change(old.median, r.median), change(old.min, r.min));
            let time_change = if by_median.abs() < by_min.abs() { by_median } else { by_min };
            let (dt, dc, db, dp) = (
                time_change,
                change(old.usage.calls as f64, r.usage.calls as f64),
                change(old.usage.bytes as f64, r.usage.bytes as f64),
                change(old.usage.peak as f64, r.usage.peak as f64),
            );
            // Within the noise of both runs a difference in time means nothing.
            let steady = (r.noise.max(old.noise) * 100.0).max(3.0);
            let time_mark = if dt.abs() <= steady {
                "~"
            } else if dt < 0.0 {
                "faster"
            } else {
                "SLOWER"
            };
            let _ = writeln!(
                out,
                "  {:<width$}  {:>+9.1}%  {:>10}  {:>6}  {:>9}  {:>+9.1}%  {:>+9.1}%  {:>+9.1}%",
                "", dt, time_mark, "", "", dc, db, dp
            );
            if let Some(limit) = self.options.fail_above
                && (dt > limit.max(steady) || dc > limit || db > limit)
            {
                failed.push(r.name.clone());
            }
        }
        print!("{out}");
        if let Some(label) = &self.options.save {
            let path = file(&self.name, label);
            if let Some(dir) = path.parent() {
                let _ = fs::create_dir_all(dir);
            }
            match fs::write(&path, dump(&self.results)) {
                Ok(()) => println!("\n  saved as {label:?}: {}", path.display()),
                Err(e) => eprintln!("cannot save {}: {e}", path.display()),
            }
        }
        if !failed.is_empty() {
            eprintln!("\nworse than allowed: {}", failed.join(", "));
            exit(1);
        }
    }
}

/// A line of a memory report, for programs that watch how much they hold rather than how long something takes.
pub fn report(what: &str, bytes: u64) {
    println!("  {what:<64} {:>12}", size(bytes));
}

fn change(old: f64, new: f64) -> f64 {
    if old == 0.0 { if new == 0.0 { 0.0 } else { 100.0 } } else { (new - old) / old * 100.0 }
}

fn time(ns: f64) -> String {
    match ns {
        n if n < 1e3 => format!("{n:.1} ns"),
        n if n < 1e6 => format!("{:.2} µs", n / 1e3),
        n if n < 1e9 => format!("{:.2} ms", n / 1e6),
        n => format!("{:.2} s", n / 1e9),
    }
}

fn size(bytes: u64) -> String {
    match bytes {
        b if b < 1 << 10 => format!("{b} B"),
        b if b < 1 << 20 => format!("{:.1} KiB", b as f64 / 1024.0),
        b => format!("{:.2} MiB", b as f64 / (1 << 20) as f64),
    }
}

/// Next to the build output, where `cargo clean` removes it.
fn file(suite: &str, label: &str) -> PathBuf {
    let target = std::env::var_os("CARGO_TARGET_DIR").map(PathBuf::from).or_else(|| {
        // The program lies somewhere below it, in a folder that depends on the layout of the build.
        let exe = std::env::current_exe().ok()?;
        exe.ancestors().find(|a| a.file_name().is_some_and(|n| n == "target")).map(PathBuf::from)
    });
    target.unwrap_or_else(|| PathBuf::from("target")).join("bench").join(format!("{suite}.{label}.tsv"))
}

fn dump(results: &[Result]) -> String {
    let mut s = String::from("# name\tmedian_ns\tnoise\tcalls\tbytes\tpeak\tmin_ns\n");
    for r in results {
        let _ = writeln!(s, "{}\t{}\t{}\t{}\t{}\t{}\t{}", r.name, r.median, r.noise, r.usage.calls, r.usage.bytes, r.usage.peak, r.min);
    }
    s
}

fn load(path: &PathBuf) -> Option<BTreeMap<String, Result>> {
    let text = fs::read_to_string(path).ok()?;
    let mut all = BTreeMap::new();
    for line in text.lines().filter(|l| !l.starts_with('#')) {
        let mut f = line.split('\t');
        let name = f.next()?.to_owned();
        let (median, noise) = (f.next()?.parse().ok()?, f.next()?.parse().ok()?);
        let usage = Usage { calls: f.next()?.parse().ok()?, bytes: f.next()?.parse().ok()?, peak: f.next()?.parse().ok()? };
        let min = f.next().and_then(|m| m.parse().ok()).unwrap_or(median);
        all.insert(name.clone(), Result { name, median, min, noise, usage, bytes: None });
    }
    Some(all)
}
