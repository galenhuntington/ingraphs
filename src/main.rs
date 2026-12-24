pub mod perm;
pub mod base;
pub mod testers;
pub mod tools;
pub mod matcher;
pub mod enumerate;
pub mod seek;
pub mod progress;
pub mod canon;
pub mod successors;
pub mod repair;
pub mod orbital_enum;
pub mod capabilities;
pub mod batches;

use base::{Graph,BitNum,Bits,MAX_SIZE};
use std::collections::{BTreeMap,BTreeSet};
use matcher::{PreparedColours,PreparedHost,PreparedPattern};
use clap::{Args,Parser,Subcommand};
use std::time::{Instant,Duration};
use std::sync::Mutex;

fn note_threads() {
    eprintln!("Threads: {}", rayon::current_num_threads());
}

pub fn enumerate(size: usize, range: Option<(usize, usize)>, prefix: &[BitNum]) {
    use std::io::Write;
    let mut out = std::io::BufWriter::new(std::io::stdout().lock());
    enumerate::enumerate_subtree(size, range, prefix, |bits| { writeln!(out, "{}", bits).unwrap() });
}

pub fn enumerate_middle(size: usize) {
    use std::io::Write;
    let mut out = std::io::BufWriter::new(std::io::stdout().lock());
    enumerate::enumerate_middle(size, |bits| { writeln!(out, "{}", bits).unwrap() });
}

// Fixed filename for all graphs used for a few operations
pub fn read<B: Bits>(size: usize) -> Vec<B> {
    let x: Vec<B> = tools::read_graphs(size, &format!("output/all{}.txt", size)).collect();
    eprintln!("Read graphs: {:?}", x.len());
    x
}

// Dummy function for experimentation
pub fn run_graphs(_size: usize) {
    // println!("{:?}", seek::seek(&Graph::from_bits(5, 30)));
    // println!("{:?}", seek::seek(&Graph::from_bits(9, 101752)));
    println!("{:?}", seek::seek_full(&Graph::from_u64(10, 2202040u64)));
    // println!("{:?}", seek::seek(&Graph::from_bits(10, 2167546)));
}

fn stats(path: String) {
    let size = MAX_SIZE; // upper bound; largest we support
    let all = tools::read_graphs::<BitNum>(size, &path);
    let mut counts = vec![0; Graph::triangle(size) + 1];
    for bn in all {
        counts[bn.count_ones() as usize] += 1;
    }
    for (i, c) in counts.iter().enumerate() {
        if *c > 0 {
            println!("{:3} {}", i, c);
        }
    }
}

fn ingraph_scan(size: usize, pool: impl Iterator<Item=Graph>) {
    let all = read::<BitNum>(size);
    // let mut count = 0;
    let mut progress = progress::Progress::new();
        // |(i, celen, val)| format!("{} {} ({})", i, celen, val));
    let mut counterexamples = BTreeSet::new();
    for (i, gr) in pool.enumerate() {
        let val = gr.bits();
        let ec = val.count_ones();
        progress.tick(|| format!("{} {} ({})", i, counterexamples.len(), val));
        let chkce = tools::noncovers(counterexamples.iter().cloned(), &gr).next();
        let counter =
            chkce.or_else(|| {
                let seek = tools::noncovers(all.iter().cloned(), &gr).next();
                if let Some(c) = seek { counterexamples.insert(c); }
                seek
            });
        // if counter.is_some() { continue }
        println!("{:?},{},{:?},{:?},{}",
            val,
            gr,
            // tools::count_symmetries(&gr),
            ec,
            counter,
            tools::timestamp(),
        );
    }
}

fn ingraph_seek(pool: impl Iterator<Item=Graph>, bailout: usize, expiration: usize, seeds: &[BitNum], rng_seed: Option<u64>) {
    let mut progress = progress::Progress::new();
    let no_time = Duration::from_secs(0);
    let mut counterexamples: BTreeSet<_> = seeds.iter().map(|&ce| (no_time, ce, 0)).collect();
    // Lazy preparation keeps untouched seeds cheap. The iterator API can
    // change order (unlike the CLI); replace cached data if that happens.
    let mut prepared = BTreeMap::new();
    for (i, gr) in pool.enumerate() {
        let val = gr.bits();
        let ec = val.count_ones();
        progress.tick(|| format!("{} {} ({})", i, counterexamples.len(), val));
        // A lot of hacky stuff here was trying to find "better" counterexamples.
        // let chkce = tools::noncovers(counterexamples.iter().map(|(_, x)| *x), &gr).next();
        let chkce = {
            let pattern = PreparedPattern::new(&gr);
            let mut ans = None;
            let vec: Vec<_> = counterexamples.iter().cloned().collect();
            for el@(d1, supb, j) in vec {
                let sup = prepared.entry(supb).or_insert_with(||
                    PreparedColours::new(&Graph::from_bits(gr.size, supb)));
                if sup.graph().size != gr.size {
                    *sup = PreparedColours::new(&Graph::from_bits(gr.size, supb));
                }
                let t0 = Instant::now();
                let chk = sup.covers(&pattern);
                let d = t0.elapsed();
                counterexamples.remove(&el);
                if chk {
                    if expiration == 0 || i < j + expiration {
                        counterexamples.insert((d.max(d1), supb, j));
                    } else {
                        // Do not retain prepared copies of expired refuters.
                        prepared.remove(&supb);
                    }
                } else {
                    counterexamples.insert((d, supb, i));
                    ans = Some(supb);
                    break
                }
            }
            ans
        };
        let counter =
            chkce.map_or_else(
                || {
                    let seek = match rng_seed {
                        Some(seed) => crate::seek::seek_seeded(&gr, bailout, seed),
                        None => crate::seek::seek(&gr, bailout),
                    };
                    if let Some(gr1) = seek.0 {
                        counterexamples.insert((no_time, gr1.bits(), i));
                        // counterexamples.insert((ce_score(&gr1), gr1.bits()));
                    }
                    (seek.0.map(|g| g.bits()), seek.1)
                },
                |x| (Some(x), 0),
            );
        // if counter.is_some() { continue }
        println!("{:?},{},{:?},{:?},{}",
            val,
            gr,
            // tools::count_symmetries(&gr),
            ec,
            counter,
            tools::timestamp(),
        );
    }
}

fn ingraph_check(sub: &Graph, list: impl Iterator<Item=Graph> + Send) -> Option<Graph> {
    use rayon::prelude::*;
    use std::sync::atomic::{AtomicU64, Ordering};
    let pattern = PreparedPattern::new(sub);
    let done = AtomicU64::new(0);
    list.par_bridge().find_map_any(|sup| {
        let d = done.fetch_add(1, Ordering::Relaxed);
        if d % 1_000_000 == 0 {
            let dm = d / 1_000_000;
            eprint!(" Progress: {}M ({})\r", dm, tools::timestamp());
            if dm % 50 == 0 { eprintln!(); }
        }
        (!PreparedColours::new(&sup).covers(&pattern)).then_some(sup)
    })
}

// Test each candidate ingraph against a shared library of counterexamples;
// a library graph H refutes candidate G if G embeds in neither H nor its
// complement.  Prints candidate,refuter (or None for survivors).
// Only one bounded batch is retained. Parallel work preserves input order.
fn cull(size: usize, candidates: impl Iterator<Item=BitNum>, library: &[BitNum],
        survivors: bool, batch_size: usize) -> std::io::Result<()> {
    use rayon::prelude::*;
    use std::io::Write;
    let library: Vec<PreparedColours> = library.iter()
        .map(|&h| PreparedColours::new(&Graph::from_bits(size, h))).collect();
    let mut out = std::io::BufWriter::new(std::io::stdout().lock());
    let info = Mutex::new((0u64, 0u64, progress::Progress::new())); // done, survived, progress
    let output = |c, s| format!("Candidates: {}, survivors: {}", c, s);
    for batch in batches::batches(candidates, batch_size) {
        let results: Vec<_> = batch.into_par_iter().map(|g| {
            let pattern = PreparedPattern::new(&Graph::from_bits(size, g));
            let hit = library.iter().find(|h| !h.covers(&pattern))
                .map(|h| h.graph().bits());
            let mut items = info.lock().unwrap();
            items.0 += 1;
            if hit.is_none() { items.1 += 1 }
            let (done, survived, _) = *items;
            items.2.tick(|| output(done, survived));
            (g, hit)
        }).collect();
        for (g, hit) in results {
            if !survivors {
                writeln!(out, "{},{:?}", g, hit)?;
            } else if hit.is_none() {
                writeln!(out, "{}", g)?;
            }
        }
        // Make every completed batch available even while the input pipe is
        // still open, or a later candidate takes a long time to check.
        out.flush()?;
    }
    let items = info.lock().unwrap();
    items.2.clear();
    let (done, survived, _) = *items;
    eprintln!("{}", output(done, survived));
    Ok(())
}

fn free_scan(sub: &Graph, list: impl Iterator<Item=Graph>) {
    let pattern = PreparedPattern::new(sub);
    let mut done = 0;
    let mut found = 0;
    for sup in list {
        done += 1;
        if !pattern.is_subgraph_of(&PreparedHost::new(&sup)) {
            found += 1;
            println!("{},{},{}", sup.bits(), sup, tools::timestamp());
        }
    }
    eprintln!("Checked {}, free: {}", done, found);
}

// Upward closure of sub-free seed graphs: repeatedly add edges keeping them
// sub-free, and for each report whether the complement covers sub.  A "false"
// in the third column is a counterexample to sub being a universal ingraph.
fn free_close(sub: &Graph, seeds: impl Iterator<Item=Graph>) {
    let pattern = PreparedPattern::new(sub);
    let mut seen = BTreeSet::new();
    let mut level = Vec::new();
    for g in seeds {
        let g = enumerate::to_best(&g);
        if seen.insert(g.bits()) { level.push(g) }
    }
    let mut count = 0;
    let mut bad = 0;
    while !level.is_empty() {
        let mut next = Vec::new();
        for g in &level {
            count += 1;
            let covered = pattern.is_subgraph_of(&PreparedHost::new(&g.complement()));
            if !covered { bad += 1 }
            println!("{},{},{},{}", g.bits(), g.edge_count(), covered, g);
            for ext in tools::bump(g, true) {
                if !seen.contains(&ext) {
                    let eg = Graph::from_bits(g.size, ext);
                    if !pattern.is_subgraph_of(&PreparedHost::new(&eg)) {
                        seen.insert(ext);
                        next.push(eg);
                    }
                }
            }
        }
        level = next;
    }
    eprintln!("Closure size: {}, counterexamples: {}", count, bad);
}

// Counts: modulo complements and symmetries, modulo symmetries, "labelled"
fn miss_counts(gr: &Graph) -> (usize, usize, u128) {
    let all = read::<BitNum>(gr.size);
    let half = match Graph::triangle(gr.size) {
        x if x % 2 == 0 => Some(x / 2),
        _ => None,
    };
    let fac = tools::factorial(gr.size);
    let mut counts = (0, 0, 0);
    for gr1 in tools::noncovers(all.iter().cloned(), gr) {
        let gr1 = Graph::from_bits(gr.size, gr1);
        let syms = fac / tools::count_symmetries(&gr1);
        // eprintln!("{} {}", gr1, syms);
        if matches!(half, Some(x) if x == gr1.edge_count()) {
            counts.0 +=
                if tools::is_subgraph_of(&gr1, &gr1.complement()) { 2 } else { 1 };
            counts.1 += 1;
            counts.2 += syms;
        } else {
            counts.0 += 2;
            counts.1 += 1;
            counts.2 += 2 * syms;
        }
    }
    counts.0 /= 2;
    counts
}

fn successors(size: usize, pool: impl Iterator<Item=BitNum>, steps: usize,
        internal_labels: bool, method: successors::Method) {
    use rayon::prelude::*;
    use std::io::Write;
    let mut pool = successors::normalize(size, pool);
    eprintln!("Input: {}", pool.len());
    for i in 1..steps {
        if pool.is_empty() { break; }
        pool = successors::step(size, &pool, method);
        eprintln!("At +{i}: {}", pool.len());
    }
    let iter = successors::extend(size, &pool, method);
    let mut out = std::io::BufWriter::new(std::io::stdout().lock());
    let mut total = 0;
    for batch in batches::batches(iter, 1024) {
        // Internal keys are deliberately NOT the public decimal convention.
        let result: Vec<_> = batch.into_par_iter().map(|key| {
            let g = key.graph(size);
            if internal_labels { g.bits() } else { enumerate::to_best(&g).bits() }
        }).collect();
        total += result.len();
        for bits in result { writeln!(out, "{}", bits).unwrap(); }
        out.flush().unwrap();
    }
    eprintln!("Final +{steps}: {}", total);
}


#[derive(Debug, Args)]
#[group(required = true, multiple = false)]
struct Library {
    /// Counterexamples file
    #[arg(short = 'f', long)]
    library_file: Option<String>,
    /// Counterexamples list
    #[arg(short, long, value_delimiter = ',')]
    library: Option<Vec<BitNum>>,
}

#[derive(Debug,Subcommand)]
enum C {
    /// Print machine-readable JSON describing this binary's limits and features
    Capabilities,
    /// Enumerate a bounded affine graph cube (worker for scripts/orbital_enum.py)
    OrbitalEnum(orbital_enum::Args),
    /// Seeded counterexample repair by exact copy counts or learned constraints
    IngraphRepair(repair::Args),
    /// Exact monochromatic copy counts, without computing repair moves
    IngraphCount(repair::CountArgs),
    /// Incremental SAT block repair (requires the sat Cargo feature)
    #[cfg(feature = "sat")]
    IngraphSat(repair::sat::Args),
    /// SAT over a partition of vertex pairs, with no fixed seed colours
    #[cfg(feature = "sat")]
    IngraphOrbitalSat(repair::sat::orbital::Args),
    /// Enumerate all graphs
    #[command(arg_required_else_help = true)]
    Enumerate {
        /// Number of vertices
        size: usize,
    },
    /// Enumerate all graphs in a range of edge counts
    EnumerateFilter {
        /// Number of vertices
        size: usize,
        /// Minimum number of edges
        min: usize,
        /// Maximum number of edges
        max: usize,
        /// Pin the rows of the top vertices, enumerating one subtree
        #[arg(long, value_delimiter = ',')]
        prefix: Vec<BitNum>,
    },
    /// Enumerate all graphs with half the possible edges modulo complements
    EnumerateMiddle {
        /// Number of vertices
        size: usize,
    },
    /// List all graphs with one fewer edge
    Retract {
        /// Graph to retract
        bits: BitNum,
    },
    /// List all graphs with one more edge
    Extend {
        /// Number of vertices
        size: usize,
        /// Graph to extend
        bits: BitNum,
    },
    /// Stats on number of graphs per edge count in a file
    // Can check against https://oeis.org/A008406/b008406.txt
    Stats {
        /// Graphs file
        path: String,
    },
    /// Number of counterexamples for a non-universal ingraph
    Misses {
        /// Number of vertices
        size: usize,
        /// Key graphs
        bits: Vec<BitNum>,
    },
    /// Scan a file of graphs for ingraphs
    // Results include counterexamples; grep None for ingraphs
    IngraphScan {
        /// Number of vertices
        size: usize,
        /// Graphs file
        path: String,
    },
    /// Try to construct counterexamples for each ingraph in a file
    IngraphSeek {
        /// Number of vertices
        size: usize,
        /// Graphs file
        path: String,
        /// Bail out after this many checks
        #[arg(long)]
        bailout: Option<usize>,
        /// Expiration for unhelpful counterexamples (0 to never expire).
        #[arg(long, default_value_t=10_000)]
        expiration: usize,
        /// Seed the counterexample pool
        #[arg(long, value_delimiter = ',', conflicts_with = "seed_file")]
        seeds: Vec<BitNum>,
        /// Seed the counterexample pool from a file
        #[arg(long)]
        seed_file: Option<String>,
        /// Repeatable branch randomness (use RAYON_NUM_THREADS=1 for reproducible traversal)
        #[arg(long)]
        rng_seed: Option<u64>,
    },
    /// Check if a single graph is an ingraph
    IngraphCheck {
        /// Number of vertices
        size: usize,
        /// Graph
        bits: BitNum,
        /// Graphs file
        path: String,
    },
    /// Filter a file of graphs to those within an edge count range
    Filter {
        /// Minimum number of edges
        min: usize,
        /// Maximum number of edges
        max: usize,
        /// Graphs file
        path: String,
    },
    /// Dump basic info on a graph
    Info {
        /// Number of vertices
        size: usize,
        /// Graph
        bits: BitNum,
    },
    /// One-edge extensions whose retracts are all in a file
    Successors {
        /// Number of vertices
        size: usize,
        /// Graphs file
        path: String,
        /// Number of successor steps (positive).
        #[arg(long, default_value = "1")]
        steps: std::num::NonZeroUsize,
        /// Owned avoids the global extension set; materialized retains it
        #[arg(long, value_enum, default_value = "owned")]
        method: successors::Method,
        /// Keep fast internal canonical labels in output, e.g. for chained successors
        #[arg(short, long)]
        internal_labels: bool,
    },
    /// Show whether a list of graphs are subgraphs of another list
    IsSubgraph {
        /// Force showing as table
        #[arg(long)]
        table: bool,
        #[arg(long)]
        color: bool,
        #[arg(help = "/ [GRAPHS] ...")]
        graphs: Vec<String>,
    },
    /// Complement of a graph
    Complement {
        /// Number of vertices
        size: usize,
        /// Graph
        bits: BitNum,
    },
    /// Scan a file of graphs for those NOT containing a given subgraph
    FreeScan {
        /// Number of vertices
        size: usize,
        /// Subgraph to seek
        bits: BitNum,
        /// Graphs file
        path: String,
    },
    /// Refute candidate ingraphs en masse against a counterexample library
    Cull {
        /// Number of vertices
        size: usize,
        /// Candidates file
        path: String,
        #[command(flatten)]
        lib: Library,
        /// List only survivors
        #[arg(short, long)]
        survivors: bool,
        /// Maximum candidates buffered at once; output is flushed after each batch
        #[arg(long, default_value = "131072")]
        batch_size: std::num::NonZeroUsize,
    },
    /// Grow subgraph-free seed graphs upward, reporting complement coverage
    FreeClose {
        /// Number of vertices
        size: usize,
        /// Subgraph to stay free of
        bits: BitNum,
        /// Seed graphs file
        path: String,
    },
    /// Canonicalize each graph in a file (decimal or graph6), print numbers
    Canon {
        /// Number of vertices
        size: usize,
        /// Graphs file
        path: String,
        /// Use the fast internal canonical labels, not the least-decimal form
        #[arg(long)]
        internal_labels: bool,
        /// Identify a graph and its complement (requires --internal-labels)
        #[arg(long, requires = "internal_labels")]
        complement: bool,
    },
    /// Output matrices for Nauty's "amtog".
    Matrix {
        /// Number of vertices
        size: usize,
        /// Graphs file
        path: String,
    },
    /// Generate random graphs
    Random {
        /// Number of vertices
        size: usize,
        /// Number of edges
        edges: Option<usize>,
        /// Number of graphs.
        #[arg(short, long, default_value_t=1)]
        count: usize,
        /// Random number seed.
        #[arg(long)]
        rng_seed: Option<u64>,
        /// Turn off canonicalization for speed.
        #[arg(long)]
        no_canon: bool,
    },
    /// Placeholder for custom operations
    Run {
        /// Number of vertices
        size: usize,
    },
}

#[derive(Debug,Parser)]
struct Cli {
    #[command(subcommand)]
    command: C,
}

fn show_iter(it: impl Iterator<Item=base::BitNum>) {
    for (i, x) in it.enumerate() {
        print!("{}{}", if i == 0 { "" } else { " " }, x);
    }
    println!();
}

fn parse_subgraph_args(strs: Vec<String>) -> Option<(Vec<BitNum>, Vec<BitNum>)> {
    let mut subs = Vec::new();
    let mut sups = Vec::new();
    let mut target = &mut subs;
    for s in strs {
        if s == "/" {
            target = &mut sups;
            continue;
        }
        target.push(s.parse().ok()?);
    }
    if subs.is_empty() || sups.is_empty() {
        None
    } else {
        Some((subs, sups))
    }
}

fn is_subgraph_bits(sub: BitNum, sup: BitNum) -> bool {
    let size = tools::infer_size(sup);
    // A matrix may compare graphs of different inferred orders. Reject an
    // oversized pattern instead of preparing a graph with out-of-range edges.
    tools::infer_size(sub) <= size
        && tools::is_subgraph_of(&Graph::from_bits(size, sub), &Graph::from_bits(size, sup))
}

#[cfg(test)]
mod cli_tests {
    use super::*;

    #[test]
    fn subgraph_matrix_handles_mixed_inferred_orders() {
        assert!(!is_subgraph_bits(BitNum::from(7u8), BitNum::from(1u8)));
        assert!(is_subgraph_bits(BitNum::from(1u8), BitNum::from(7u8)));
        assert!(is_subgraph_bits(base::ZERO, BitNum::from(1u8)));
        assert!(!is_subgraph_bits(BitNum::from(1u8), base::ZERO));
    }
}

pub fn main() {
    let args = Cli::parse();
    match args.command {
        C::Capabilities => println!("{}", capabilities::json()),
        C::OrbitalEnum(args) => {
            if let Err(error) = orbital_enum::run(args) {
                eprintln!("orbital-enum: {error}");
                std::process::exit(2);
            }
        }
        C::IngraphRepair(args) => repair::run(args),
        C::IngraphCount(args) => repair::count_hosts(args),
        #[cfg(feature = "sat")]
        C::IngraphSat(args) => repair::sat::run(args),
        #[cfg(feature = "sat")]
        C::IngraphOrbitalSat(args) => repair::sat::orbital::run(args),
        C::Enumerate { size } => {
            enumerate(size, None, &[]);
        }
        C::EnumerateFilter { size, min, max, prefix } => {
            enumerate(size, Some((min, max)), &prefix);
        }
        C::EnumerateMiddle { size } => {
            let tri = Graph::triangle(size);
            let half = tri / 2;
            if tri.is_multiple_of(2) {
                enumerate_middle(size);
            } else {
                enumerate(size, Some((half, half)), &[]);
            }
        }
        C::Run { size } => {
            run_graphs(size);
        }
        C::Retract { bits } => {
            let gr = tools::infer_graph(bits);
            let seen = tools::bump(&gr, false);
            show_iter(seen.into_iter());
        }
        C::Extend { size, bits } => {
            let gr = Graph::from_bits(size, bits);
            let seen = tools::bump(&gr, true);
            show_iter(seen.into_iter());
        }
        C::Stats { path } => {
            stats(path);
        }
        C::Misses { size, bits } => {
            for bits in bits {
                let gr = Graph::from_bits(size, bits);
                let counts = miss_counts(&gr);
                println!("{},{},{},{},{}", gr.bits(), counts.0, counts.1, counts.2, gr);
            }
        }
        C::IngraphScan { size, path } => {
            let pool = tools::read_graphs(size, &path);
            ingraph_scan(size, pool);
        }
        C::IngraphSeek { size, path, bailout, seeds, seed_file, expiration, rng_seed } => {
            if bailout != Some(0) { note_threads() }
            let pool = tools::read_graphs(size, &path);
            let seeds = seed_file.map_or(seeds, |f| tools::read_graphs(size, &f).collect());
            ingraph_seek(pool, bailout.unwrap_or(usize::MAX), expiration, &seeds, rng_seed);
        }
        C::IngraphCheck { size, bits, path } => {
            note_threads();
            let gr = Graph::from_bits(size, bits);
            let ans = ingraph_check(&gr, tools::read_graphs(size, &path));
            println!("{:?} {} {:?} {:?}",
                bits,
                gr,
                ans.map(|x| x.bits()),
                ans.map(|x| format!("{}", x))
            );
        }
        C::Filter { min, max, path } => {
            for g in tools::read_graphs::<BitNum>(max, &path) {
                let ct = g.count_ones() as usize;
                if ct >= min && ct <= max {
                     println!("{},{}", g, g.count_ones())
                }
            }
        }
        C::Info { size, bits } => {
            let gr = Graph::from_bits(size, bits);
            println!("{} {} ({}) {} syms:{} degree_row:{:?}",
                bits, gr, bits.count_ones(), bits.show_bits(), tools::count_symmetries(&gr),
                tools::build_sorted_row(&gr));
        }
        C::Successors { size, path, steps, internal_labels, method } => {
            note_threads();
            let pool = tools::read_graphs(size, &path);
            successors(size, pool, steps.get(), internal_labels, method);
        }
        C::IsSubgraph { table, color, graphs } => {
            let (subs, sups) = parse_subgraph_args(graphs).unwrap_or_else(||
                clap::Error::new(clap::error::ErrorKind::InvalidValue).exit()
            );
            let table = table || (subs.len() > 1 && sups.len() > 1);
            let width = if table {
                subs.iter().chain(sups.iter())
                    .map(|x| format!("{}", x).len()).max().unwrap_or(0).max(5)
                } else {
                    0
                };
            if table {
                print!(" {:width$}", "", width=width);
                for sup in sups.iter() {
                    print!(" {:width$}", sup, width=width);
                }
                println!();
            }
            for sub in subs {
                if table { print!(" {:width$}", sub, width=width) }
                for &sup in sups.iter() {
                    let ans = is_subgraph_bits(sub, sup);
                    print!(" {}{:>width$}{}",
                        if color { if ans { "\x1b[01;32m" } else { "\x1b[01;31m" } } else { "" },
                        ans,
                        if color { "\x1b[00m" } else { "" },
                        );
                }
                if table { println!() }
            }
            if !table { println!() }
        }
        C::Complement { size, bits } => {
            let gr = enumerate::to_best(&Graph::from_bits(size, bits).complement());
            println!("{}", gr.bits());
        }
        C::FreeScan { size, bits, path } => {
            let gr = Graph::from_bits(size, bits);
            free_scan(&gr, tools::read_graphs(size, &path));
        }
        C::Cull { size, path, lib, survivors, batch_size } => {
            note_threads();
            let lib: Vec<BitNum> = lib.library_file
                .map_or_else(|| lib.library.unwrap(), |l| tools::read_graphs(size, &l)
                .collect());
            eprintln!("Library: {}, batch size: {}", lib.len(), batch_size);
            let candidates = tools::read_graphs(size, &path);
            if let Err(error) = cull(size, candidates, &lib, survivors, batch_size.get()) {
                eprintln!("cull output: {}", error);
                std::process::exit(1);
            }
        }
        C::FreeClose { size, bits, path } => {
            let gr = Graph::from_bits(size, bits);
            free_close(&gr, tools::read_graphs(size, &path));
        }
        C::Canon { size, path, internal_labels, complement } => {
            use std::io::Write;
            let mut out = std::io::BufWriter::new(std::io::stdout().lock());
            for g in tools::read_graphs::<Graph>(size, &path) {
                let canonical = if internal_labels {
                    let key = canon::key(&g);
                    let key = if complement { key.min(canon::key(&g.complement())) } else { key };
                    key.graph(size)
                } else {
                    enumerate::to_best(&g)
                };
                writeln!(out, "{}", canonical.bits()).unwrap();
            }
        }
        C::Matrix { size, path } => {
            for g in tools::read_graphs::<Graph>(size, &path) {
                print!("n={size} t");
                for i in 0 .. size {
                    for j in i+1 .. size {
                        print!(" {}", g.edges.get((i, j)) as u8);
                    }
                }
                println!();
            }
        }
        C::Random { size, edges, count, rng_seed, no_canon } => {
            // TODO update rand crate; it's changed a lot
            use rand::{Rng,rngs::StdRng,SeedableRng};
            let rng = &mut StdRng::seed_from_u64(rng_seed.unwrap_or_else(
                || rand::thread_rng().r#gen()));
            for _ in 0..count {
                let g = match edges {
                    Some(e) => base::random_graph_edges(rng, size, e),
                    _       => base::random_graph(rng, size),
                };
                let g = if no_canon { g } else { enumerate::to_best(&g) } ;
                println!("{}", g.edges.0.0);
            }
        }
    }
}
