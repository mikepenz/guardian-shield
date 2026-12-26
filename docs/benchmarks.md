# Benchmarks

Speed and memory are part of the product: the service sits in the way of every install and every commit. The benchmarks
exist to find what is slow, to show that a change made it faster, and to keep it from getting slower again. None of them
may be won by checking less. A faster check that decides differently is a bug, and the tests that come with each change
here say so.

## Running

```sh
scripts/bench.sh                       # everything, a few minutes
scripts/bench.sh --save before         # keep the numbers
# change something
scripts/bench.sh --compare before      # run again and show the difference
scripts/bench.sh forms/ --quick        # only cases with "forms/" in the name, shorter
cargo bench -p guardian-secrets --bench secrets -- --list
cargo bench -p guardian-proxy --bench memory    # resident memory, with the allocator the service really uses
```

Each case shows the median time, the fastest time, how much the samples differ (`noise`), the speed where it has a size,
and what the allocator was asked for in one call: number of calls, bytes and the most held at once.

- **Allocations are exact.** A change of 1% is a change. Use them first.
- **Time is not.** Everything else on the Mac slows it down. `--compare` takes the smaller of the changes of the median
  and of the fastest call, and says `~` within the noise. Repeat a result that matters, on a quiet machine.
- The numbers are kept in `target/bench/<crate>.<name>.tsv`, so `cargo clean` removes them. They are not committed:
  they only mean something on the machine that made them.

The harness is `crates/guardian-bench`. It has no dependencies, so a benchmark never changes the supply chain, and it
counts allocations with a global allocator that costs one relaxed load per call while nothing is measured.

## What is measured

| Crate | File | What a person waits for |
| --- | --- | --- |
| guardian-secrets | `benches/secrets.rs` | Looking for secrets in text by form and by name (every added line of a commit), and the audit of a home folder with hundreds of projects. Clean code, minified files, lockfiles and text with secrets in it. |
| guardian-commit | `benches/commit.rs` | `git commit`: the check of what is staged in a real repository, a secret that has to be searched for in 300 commits, files that Git calls binary, the list of what was let through. |
| guardian-core | `benches/core.rs` | The decision for a version, for a whole listing of versions, advisories and version comparison; the database lookups that every request makes; OSV records. |
| guardian-registry | `benches/registry.rs` | Reading and rewriting listings of npm, PyPI, Maven, Cargo and RubyGems, the proof of a file, lockfiles, and the classification of every request. |
| guardian-proxy | `benches/proxy.rs` | A request through the proxy, with TLS, to a local registry: a listing from memory or decided again, a download that is known, new or held back, 32 MiB checked while it streams, 64 at once. The bare pass-through request is the floor. |
| guardian-proxy | `benches/memory.rs` | Resident memory after a large listing, with several at once, and after the service was idle. |

Where a case needs data, it is made by `guardian_bench::data`, always the same, and never holds a real secret.
Allocations in `proxy.rs` count the whole process, which also has the registry and the client of the test.

## What the first round found

Medians from one Mac, before and after. Time moves with the load of the machine; the allocation numbers do not.

| Where | Before | After | How |
| --- | --- | --- | --- |
| Commit with 30 files that Git calls binary | 238 ms | 30 ms | One run of `git cat-file --batch` instead of one per file |
| Deciding a listing of 1500 versions | 2.9 ms | 0.5 ms | What is the same for every version of a package (trust, denials, approvals, advisories) is found once |
| Proof of one cargo version | 340 µs | 99 µs | Only lines that can name the version are read as JSON; one with an escape is always read |
| Proof of one PyPI file | 391 µs | 252 µs | The same |
| Name based search, allocations per MiB of code | 56,963 | 6 | The words of a name are taken apart on the stack |
| Hash to hex, per call | one allocation per byte | one | |

Open leads, found by the benchmarks and not yet worth their risk: the proof of an npm version reads the whole document
(0.6 ms for 1.7 MiB, once per version that is downloaded); a listing is copied three times while it is decided; the
service keeps some 20 MB more after a very large listing than before it (`benches/memory.rs`).

## The windows of the app

A screen of the app is a question to the service, which works it out from the database. Each takes a while on a Mac
with a lot of history, and several run at once while downloads arrive. They are timed on a database like a busy one
(120 projects, 18,000 versions in use, 400,000 advisories, 180,000 downloads over a year):

    cargo test -p guardiand --release timings -- --ignored --nocapture
    BUSY=1 cargo test -p guardiand --release timings -- --ignored --nocapture   # with downloads arriving

What it found, and what was done, with the time of a question while downloads arrive:

| Question | Before | After |
|---|---|---|
| Statistics, 12 months | 4.7 s | 0.8 s the first time, then kept for 10 s |
| Statistics, 30 days | 240 ms | 160 ms, then kept for 3 s |
| Overview, Projects, Packages | 110 to 250 ms | 100 to 190 ms, and no longer behind each other |

- All questions of the windows shared the one connection to the database with the decisions of the proxy. They now have
  connections of their own (`Store::query`, `findings`, `waiting`), so a slow screen cannot make a download wait, or
  another screen.
- Statistics read the table of downloads six times. The figures that follow from the others are no longer read again,
  the dates are worked out for quarters of an hour and not for every download, and there are covering indexes. A test
  keeps the first version of the code and checks that both give the same figures for every period.
- The answer for the statistics is kept for a few seconds, and asked once when several windows ask at once. Nothing that
  a person decides on is kept: what waits, what is blocked and what is allowed is always asked afresh.
- The app shows what a screen showed last while the new answer is on its way, and looks again once at a time.

Still open: `Store::findings` takes 60 ms with 18,000 versions in use, almost all of it reading the advisories.
Every screen with problems in it pays that. A list of the findings that is kept until a version, a project or an
advisory changes would remove it.
