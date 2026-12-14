//! One-edge extensions all of whose one-edge retractions are in the pool.
use crate::{
    base::{BitNum, Bits, Graph, MAX_SIZE, bit},
    batches::batches,
    canon::{self, Key},
};
use rayon::prelude::*;
use std::collections::BTreeSet;

const BATCH_SIZE: usize = 1024;

/// Canonicalize an arbitrary input pool, e.g. from geng, labelg, or a
/// different nauty version, deduplicating isomorphs.
pub fn normalize(size: usize, pool: impl Iterator<Item=BitNum>) -> BTreeSet<Key> {
    assert!(size <= MAX_SIZE, "unsupported graph order");
    let mut normalized = BTreeSet::new();
    for batch in batches(pool, BATCH_SIZE) {
        let keys: Vec<_> = batch
            .into_par_iter()
            .map(|bits| canon::key(&Graph::from_bits(size, bits)))
            .collect();
        normalized.extend(keys);
    }
    normalized
}

/// One step: successors of normalized pool as Key set for refeeding
pub fn step(size: usize, pool: &BTreeSet<Key>) -> BTreeSet<Key> {
    let mut next = BTreeSet::new();
    for batch in batches(candidates(size, pool).into_iter(), BATCH_SIZE) {
        let keys: Vec<_> = batch
            .into_par_iter()
            .filter(|&key| survives(size, pool, key))
            .collect();
        next.extend(keys);
    }
    next
}

/// One step, streamed, as graphs
pub fn extend(size: usize, pool: BTreeSet<Key>) -> impl Iterator<Item=Graph> {
    let extensions = candidates(size, &pool);
    // Every worker consults the SAME complete pool. Batching the work does
    // not partition the mathematical frontier. Collect preserves key order.
    batches(extensions.into_iter(), BATCH_SIZE).flat_map(move |batch| {
        batch
            .into_par_iter()
            .filter(|&key| survives(size, &pool, key))
            .map(|key| key.graph(size))
            .collect::<Vec<_>>()
    })
}

/// All one-edge extensions of pool members, deduplicated.
fn candidates(size: usize, pool: &BTreeSet<Key>) -> BTreeSet<Key> {
    assert!(size <= MAX_SIZE, "unsupported graph order");
    let mut extensions = BTreeSet::new();
    for batch in batches(pool.iter().copied(), BATCH_SIZE) {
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

/// Whether every one-edge retraction of `key` is in the pool.
fn survives(size: usize, pool: &BTreeSet<Key>, key: Key) -> bool {
    let gr = key.graph(size);
    // Stop at the first missing retraction. Repeated isomorphic retractions
    // are harmless; avoid allocating a set for each candidate extension.
    let mut remaining = gr.bits();
    while remaining != 0 {
        let b = remaining.trailing_zeros();
        remaining &= remaining - 1;
        let retraction = Graph::from_bits(size, gr.bits() ^ bit(b as usize));
        if !pool.contains(&canon::key(&retraction)) {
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

    pub fn generate(size: usize, pool: impl Iterator<Item = BitNum>)
            -> impl Iterator<Item = Graph> {
        extend(size, normalize(size, pool))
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
                    let actual = generate(size, shuffled.into_iter())
                        .map(|g| enumerate::to_best(&g).bits())
                        .collect();
                    assert_eq!(expected, actual, "n={size}, stride={stride}");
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
}
