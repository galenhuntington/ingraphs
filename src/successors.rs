//! One-edge extensions all of whose one-edge retractions are in the pool.
use crate::{
    base::{BitNum, Bits, Graph, MAX_SIZE, bit},
    batches::batches,
    canon::{self, Key},
};
use rayon::prelude::*;
use std::collections::BTreeSet;

const BATCH_SIZE: usize = 1024;
// Bound accepted output awaiting the caller, including on a complete level.
const PARENT_BATCH_SIZE: usize = 256;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, clap::ValueEnum)]
pub enum Method {
    /// Emit only from the least canonical parent; do not retain all extensions.
    #[default]
    Owned,
    /// Retain the deduplicated extension set (the original, higher-memory method).
    Materialized,
}

/// Sorted, unique, exact keys. Kept private so binary search and ownership
/// cannot accidentally be used with an unsorted or non-normalized pool.
pub struct Pool(Vec<Key>);

impl Pool {
    fn from_keys(mut keys: Vec<Key>) -> Self {
        keys.par_sort_unstable();
        keys.dedup();
        keys.shrink_to_fit();
        Self(keys)
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    fn contains(&self, key: &Key) -> bool {
        self.0.binary_search(key).is_ok()
    }
}

/// Canonicalize an arbitrary input pool, e.g. from geng, labelg, or a
/// different nauty version, deduplicating isomorphs.
pub fn normalize(size: usize, pool: impl Iterator<Item = BitNum>) -> Pool {
    assert!(size <= MAX_SIZE, "unsupported graph order");
    let mut normalized = Vec::new();
    for batch in batches(pool, BATCH_SIZE) {
        let keys: Vec<_> = batch
            .into_par_iter()
            .map(|bits| canon::key(&Graph::from_bits(size, bits)))
            .collect();
        normalized.extend(keys);
    }
    Pool::from_keys(normalized)
}

/// Intermediate steps retain only their accepted output, then sort it for
/// membership tests at the next step. The final step uses the SAME iterator
/// directly, without collecting the accepted frontier.
pub fn step(size: usize, pool: &Pool, method: Method) -> Pool {
    Pool::from_keys(extend(size, pool, method).collect())
}

/// One step, streamed, as exact keys. Every worker consults the SAME complete
/// parent pool. Ordering is deterministic within a method, not across methods.
pub fn extend(size: usize, pool: &Pool, method: Method) -> Box<dyn Iterator<Item = Key> + '_> {
    assert!(size <= MAX_SIZE, "unsupported graph order");
    match method {
        Method::Owned => Box::new(pool.0.chunks(PARENT_BATCH_SIZE).flat_map(move |batch| {
            batch
                .par_iter()
                .flat_map_iter(|&parent| {
                    // Local deduplication is essential: several edge additions to
                    // this parent can produce the same isomorphism class.
                    canon::bump(&parent.graph(size), true)
                        .into_iter()
                        .filter(move |&child| survives(size, pool, child, Some(parent)))
                })
                .collect::<Vec<_>>()
        })),
        Method::Materialized => {
            let extensions = candidates(size, pool);
            Box::new(
                batches(extensions.into_iter(), BATCH_SIZE).flat_map(move |batch| {
                    batch
                        .into_par_iter()
                        .filter(|&key| survives(size, pool, key, None))
                        .collect::<Vec<_>>()
                }),
            )
        }
    }
}

/// All one-edge extensions of pool members, deduplicated.
fn candidates(size: usize, pool: &Pool) -> BTreeSet<Key> {
    assert!(size <= MAX_SIZE, "unsupported graph order");
    let mut extensions = BTreeSet::new();
    for batch in batches(pool.0.iter().copied(), BATCH_SIZE) {
        // Deduplicate in thread-local sets, then merge a bounded batch into
        // the global set. Collecting a flat parallel iterator here would
        // temporarily retain EVERY raw extension, including duplicates.
        let partial = batch
            .into_par_iter()
            .fold(BTreeSet::new, |mut set, key| {
                set.extend(canon::bump(&key.graph(size), true));
                set
            })
            .reduce(BTreeSet::new, |mut a, mut b| {
                a.append(&mut b);
                a
            });
        extensions.extend(partial);
    }
    extensions
}

/// All retractions must be present. When ownership is requested, `parent`
/// must also be their least INTERNAL key (not the public least-decimal label).
/// Every surviving child has exactly one such parent; local dedup above then
/// ensures exactly one emission without a global extension/seen set.
fn survives(size: usize, pool: &Pool, key: Key, parent: Option<Key>) -> bool {
    let gr = key.graph(size);
    // Stop at the first missing retraction. Repeated isomorphic retractions
    // are harmless; avoid allocating a set for each candidate extension.
    let mut remaining = gr.bits();
    while remaining != 0 {
        let b = remaining.trailing_zeros();
        remaining &= remaining - 1;
        let retraction = Graph::from_bits(size, gr.bits() ^ bit(b as usize));
        let retract = canon::key(&retraction);
        if parent.is_some_and(|p| retract < p) || !pool.contains(&retract) {
            return false;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{enumerate, perm::Perm, tools};
    use rand::{SeedableRng, rngs::StdRng};

    fn legacy(size: usize, pool: &[BitNum]) -> BTreeSet<BitNum> {
        let pool: BTreeSet<_> = pool.iter().copied().collect();
        let extensions: BTreeSet<_> = pool
            .iter()
            .flat_map(|&g| tools::bump(&Graph::from_bits(size, g), true))
            .collect();
        extensions
            .into_iter()
            .filter(|&g| {
                tools::bump(&Graph::from_bits(size, g), false)
                    .iter()
                    .all(|r| pool.contains(r))
            })
            .collect()
    }

    pub fn generate(
        size: usize,
        pool: impl Iterator<Item = BitNum>,
    ) -> impl Iterator<Item = Graph> {
        let pool = normalize(size, pool);
        extend(size, &pool, Method::Owned)
            .map(|key| key.graph(size))
            .collect::<Vec<_>>()
            .into_iter()
    }

    #[test]
    fn all_small_levels_and_partial_pools_match_legacy() {
        let mut rng = StdRng::seed_from_u64(20260924);
        for size in 2..=6 {
            let mut levels = vec![Vec::new(); Graph::triangle(size) + 1];
            enumerate::enumerate_graphs(size, None, |bits| {
                levels[bits.count_ones() as usize].push(bits)
            });
            for level in levels {
                for stride in 1..=3 {
                    let pool: Vec<_> = level.iter().copied().step_by(stride).collect();
                    let expected = legacy(size, &pool);
                    let shuffled = pool
                        .iter()
                        .map(|&bits| {
                            let g = Graph::from_bits(size, bits);
                            g.renumber(&Perm::random(&mut rng, size)).bits()
                        })
                        .collect::<Vec<_>>();
                    let normalized = normalize(size, shuffled.into_iter());
                    for method in [Method::Owned, Method::Materialized] {
                        let actual: Vec<_> = extend(size, &normalized, method)
                            .map(|key| enumerate::to_best(&key.graph(size)).bits())
                            .collect();
                        let unique: BTreeSet<_> = actual.iter().copied().collect();
                        assert_eq!(actual.len(), unique.len(), "duplicate emission: {method:?}");
                        assert_eq!(expected, unique, "n={size}, stride={stride}, {method:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn empty_input_and_duplicate_inputs() {
        let f = |x: u8| BitNum::from(x);
        assert_eq!(generate(0, std::iter::empty()).count(), 0);
        assert_eq!(generate(1, [0, 0].map(f).into_iter()).count(), 0);
        assert_eq!(generate(3, [1, 1, 2, 4].map(f).into_iter()).count(), 1);
    }

    #[test]
    fn repeated_steps_match_both_methods_and_stop_at_empty() {
        for size in 0..=5 {
            let mut owned = normalize(size, [BitNum::from(0u8)].into_iter());
            let mut materialized = normalize(size, [BitNum::from(0u8)].into_iter());
            for _ in 0..Graph::triangle(size) + 3 {
                owned = step(size, &owned, Method::Owned);
                materialized = step(size, &materialized, Method::Materialized);
                assert_eq!(owned.0, materialized.0);
            }
            assert!(owned.is_empty());
        }
    }

    #[test]
    fn parallel_output_is_identical_and_input_order_independent() {
        let mut pool = Vec::new();
        enumerate::enumerate_graphs(6, None, |bits| {
            if bits.count_ones() == 7 {
                pool.push(bits);
            }
        });
        let expected = legacy(6, &pool);
        // Duplicates span multiple normalization batches.
        let duplicated: Vec<_> = pool
            .iter()
            .copied()
            .cycle()
            .take(3 * BATCH_SIZE + 7)
            .collect();
        let run = |threads, values: Vec<_>| {
            rayon::ThreadPoolBuilder::new()
                .num_threads(threads)
                .build()
                .unwrap()
                .install(|| {
                    generate(6, values.into_iter())
                        .map(|g| g.bits())
                        .collect::<Vec<_>>()
                })
        };
        let serial = run(1, duplicated.clone());
        let parallel = run(4, duplicated.into_iter().rev().collect());
        assert_eq!(serial, parallel);
        assert_eq!(
            serial
                .iter()
                .map(|&b| enumerate::to_best(&Graph::from_bits(6, b)).bits())
                .collect::<BTreeSet<_>>(),
            expected
        );
    }

    #[test]
    fn highest_edge_input_has_both_two_edge_successors() {
        let pool = [bit(Graph::triangle(MAX_SIZE) - 1)];
        let next: Vec<_> = generate(MAX_SIZE, pool.into_iter()).collect();
        // P3 + isolates and two disjoint edges + isolates.
        assert_eq!(next.len(), 2);
        assert!(next.iter().all(|g| g.edge_count() == 2));
        assert_eq!(
            next.iter()
                .map(|g| (0..g.size).map(|v| g.degree_of(v)).max().unwrap())
                .collect::<BTreeSet<_>>(),
            BTreeSet::from([1, 2])
        );
    }

    /// Container-only comparison: same raw fixed-width values, not a graph
    /// enumeration or a correctness test of a bound. Run each mode in a fresh
    /// process under /usr/bin/time to measure peak RSS separately.
    #[test]
    #[ignore = "opt-in pool storage benchmark; requires GRAPHY_POOL_BENCH_FILE and GRAPHY_POOL_BENCH_STORAGE"]
    fn pool_storage_benchmark() {
        use std::{hint::black_box, time::Instant};
        let path = std::env::var("GRAPHY_POOL_BENCH_FILE").unwrap();
        let storage = std::env::var("GRAPHY_POOL_BENCH_STORAGE").unwrap();
        let order: usize = std::env::var("GRAPHY_POOL_BENCH_ORDER")
            .unwrap_or_else(|_| MAX_SIZE.to_string())
            .parse()
            .unwrap();
        assert!((2..=MAX_SIZE).contains(&order));
        let limit: usize = std::env::var("GRAPHY_POOL_BENCH_LIMIT")
            .unwrap_or_else(|_| "1000000".into())
            .parse()
            .unwrap();
        // Raw values deliberately avoid confounding container costs with
        // canonicalization. BitNum and Key have identical size and ordering.
        let input = || tools::read_graphs::<BitNum>(order, &path).take(limit);
        let started = Instant::now();
        enum Storage {
            Vector(Vec<BitNum>),
            Tree(BTreeSet<BitNum>),
        }
        let (pool, len) = match storage.as_str() {
            "vec" => {
                let mut keys: Vec<_> = input().collect();
                keys.sort_unstable();
                keys.dedup();
                keys.shrink_to_fit();
                let len = keys.len();
                (Storage::Vector(keys), len)
            }
            "tree" => {
                let mut keys = BTreeSet::new();
                for key in input() {
                    keys.insert(key);
                }
                let len = keys.len();
                (Storage::Tree(keys), len)
            }
            _ => panic!("use vec or tree"),
        };
        let build = started.elapsed();
        // A shared bounded query buffer, with hits and varied edge toggles.
        let queries: Vec<_> = input()
            .take(8192)
            .enumerate()
            .flat_map(|(i, key)| [key, key ^ bit((37 * i + 17) % Graph::triangle(order))])
            .collect();
        let started = Instant::now();
        let mut hits = 0usize;
        for _ in 0..100 {
            for key in &queries {
                hits += black_box(match &pool {
                    Storage::Vector(keys) => keys.binary_search(black_box(key)).is_ok(),
                    Storage::Tree(keys) => keys.contains(black_box(key)),
                }) as usize;
            }
        }
        eprintln!(
            "POOL_STORAGE storage={storage} keys={len} build_s={} query_s={} hits={hits}",
            build.as_secs_f64(),
            started.elapsed().as_secs_f64()
        );
    }
}
