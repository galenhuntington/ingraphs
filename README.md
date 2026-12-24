This is code for my article [Dense Universal
Ingraphs](https://galen.xyz/ingraphs/).  It provides several tools
for working on this problem.  It is written in Rust with some C,
and is quite rough, but usable.

In the `proofs` directory are instructions for verifying the claims
in the article.

## Problem

A universal ingraph for _n_ is a graph G such that for any graph H
on _n_ vertices, G is a subgraph of either H or the complement of H.

For example, a universal ingraph for 6 is the five-vertex graph
looking like ☐_.

The goal is to find universal ingraphs with the most number of edges.

## Code

This code has a smorgasbord of operations aimed towards finding and
analyzing ingraphs.  Some of it could be better documented.

Graphs are represented by decimal numbers (perhaps not the best system
but adequate).

### Building and native canonicalization

`cargo build --release` now builds a pinned, bundled nauty 2.9.3 backend
for internal isomorphism keys. Native builds on POSIX systems require a
C11 compiler, `sh`, and the usual configure utilities. Cargo configures
the bundled headers in its build directory and links the C code statically;
there is no make step, libclang/bindgen requirement, download during the
build, or dependency on the separately built `nauty-prune` directory.

For a binary tuned to the build machine:

```sh
cargo build --release --features native
```

Release C compilation already uses `-O3`; `native` adds `-march=native` to
the C backend. Such binaries may not run on older/different CPUs. This
feature does not change Rust's target CPU; set `RUSTFLAGS='-C target-cpu=native'`
too if desired. `CC` and `CFLAGS` retain their normal `cc`-crate meanings.
The actual C command is recorded in
`target/release/build/graphy-*/out/nauty/compiler.txt`.

`cargo build --release --no-default-features` selects the pure-Rust
canonical-key fallback and needs no C toolchain; this is also the current
option for cross-compilation or non-POSIX targets. The existing `u64`
feature can be combined with either backend.

### Integer widths and separate executables

The default packed graph type is `u128` (up to 16 vertices). Feature `u64`
supports 11 vertices; feature `u256` uses `ethnum::U256` and supports 23.
`u64` and `u256` are mutually exclusive. Copy counts and symmetry factors
use checked `u128` arithmetic in **all** builds, with `i128` move deltas;
even the pre-symmetry counts fit at these orders. Packed edge/SAT masks
must use `base::bit(index)`, `one_bits(count)`, or `BitVec` operations, not
an inferred `1 << index`: U256's mixed primitive operators can silently
perform the latter shift or complement in only 128 bits. Bounds checks
on the bit API remain active in release builds. Vertex sets remain `u32`.

Build both executables without clobbering either:

```sh
cargo build --release --bin graphy --features sat,native
cargo build --release --bin graphy-u256 --features u256,sat,native
target/release/graphy capabilities
target/release/graphy-u256 capabilities
```

Omit `sat` if unneeded (SAT builds additionally require C++ and libclang;
see the SAT section below). `native` is optional too. The wide target is a
thin source wrapper, not a shell script, and has no runtime dispatch cost.
Cargo features are still **package-wide**: using `--features u256` without
`--bin graphy-u256` can also build a wide executable named `graphy`. Likewise,
explicitly naming `graphy` does not disable a feature. Use the commands
above and check `capabilities` when in doubt; `cargo run` defaults to `graphy`.
`cargo test --all-features` deliberately fails because it selects both widths.

`capabilities` prints a single JSON object with schema `graphy-capabilities-v1`,
`bit_width`, `max_order`, `max_edges`, `copy_count_bits`, backend booleans, and
the enumeration worker's variable cap. Campaign launchers query the selected
binary before scheduling work, so for n=17..23 use, for example:

```sh
python3 scripts/orbital_sat.py --binary target/release/graphy-u256 --order 17 \
    --candidate 63 --template cycle:17 --ledger output/orbital17-control.sqlite \
    --seconds 10 --batch 10000
```

This is a quick positive control (K4 versus Paley17), not a new refutation.
The same `--binary` option works with repair, vertex-SAT, seed preparation,
and enumeration launchers. `GRAPHY_BINARY` overrides their default, including
the Python integration tests. Width support is not a promise of feasible
runtime at the largest order. Python masks and graph columns in the ledgers
already support arbitrary-size integers; orbital variable limits are no
longer hard-coded to 120. Capability metadata is saved with new SAT campaigns.

Existing n<=16 SAT ledgers can be reused; vertex-core keys are revalidated
when the binary changes. Read-only status/export needs no binary. Exhaustive
enumeration ledgers deliberately pin their binary hash: keep that executable
and use `--legacy-binary` if it predates `capabilities`, rather than changing
its recorded hash. This escape hatch is **only** for the n=8/16 enumeration
worker, not SAT or repair. Do not trust n>=17 repair/counting/SAT exclusions
produced by the pre-fix wide implementation; rerun them with the corrected
binary. The old backup is useful for comparison, not as a correctness oracle
for those methods.

### Canonical keys and successors

`successors` normalizes every input graph into an exact native key, so its
input may use graphy's minimum-decimal labels, arbitrary decimal labels,
or graph6 from `geng`/`labelg`. It stops checking an extension at its first
missing retraction. Output is one minimum-decimal integer per line. For
chained calls, `--internal-labels` (or `-i`) skips conversion back to
minimum-decimal form on intermediate output; the next call accepts those
labels directly. This avoids making the legacy canonicalizer the output
bottleneck. Omit the flag on the last stage if minimum-decimal output is wanted.
The legacy `--max` path has been removed.
Normalization, extension generation, retraction checks, and final label
conversion use Rayon workers (`RAYON_NUM_THREADS=6`, for example). The default
`--method owned` emits a child only from its least internal-canonical parent.
It retains the **complete parent set** in a sorted, deduplicated vector and
uses binary search for membership. There is no global extension/seen set:
only local per-parent deduplication and bounded output batches. This saves
memory at the cost of repeating some retraction checks. `--method materialized`
retains the original global extension set as a higher-memory alternative.
Output is deterministic across thread counts within either method, but the
methods have different output orders. Neither promises public numeric order.
Do not compute successors independently on frontier shards and concatenate:
each extension's retractions must be checked against the whole parent set.
`--steps K` performs K positive successor steps in one process without repeated
parsing/canonicalization or public label conversion between levels; zero is
rejected. Intermediate steps hold both the current and accepted next frontier
until the latter is ready. Only the final step streams its accepted output.
Empty frontiers stop the chain early. The initial normalization buffers all
input keys before sorting/deduplicating; vector capacity and allocator overhead
also contribute to peak RSS. This is low-memory, not constant-memory.
When piping multiple processes, divide the thread budget between them; using
`--steps` or saving each stage instead avoids overlapping large parent pools.
`canon`, `enumerate`, `extend`, and `retract` retain their original semantics.
The minimum-decimal canonicalizer now tries a degree-ordered relabeling as
an initial upper bound (only if its integer is smaller), before the unchanged
exact search. This greatly reduces conversion costs for many nauty-labeled
graphs with isolated vertices; it does not change the minimum sought.

`seek()` and the search phase of `ingraph-seek` use exact native keys too,
while keeping working graph labels separate. Only a returned witness is
converted to minimum-decimal form. The matcher-only seed phase reuses prepared
candidates and two-colour library graphs (see below).
For repeatable bounded experiments:

```sh
RAYON_NUM_THREADS=1 target/release/graphy ingraph-seek 14 output/batches/all14 \
    --bailout 3000 --rng-seed 20260924
```

A fixed seed and one worker give the same traversal with either key backend.
Multiple workers remain scheduling-dependent. The bailout is a soft cap on
distinct cached states (concurrent insertions can overshoot slightly); hitting
it now cancels sibling branches. **`None` from a bounded run is inconclusive,**
not a universality certificate. `--bailout 0` still skips the search.

### Prepared subgraph matching

The existence matcher in `src/matcher.rs` now rejects impossible component
packings before backtracking. Every connected candidate component must fit
inside one host component; several candidate components may share a host
component. This is a necessary check, not a substitute for the exact matcher.
For example, components of sizes `10+7+1` cannot fit into `14+4`.

`PreparedPattern`, `PreparedHost`, and `PreparedColours` own immutable graphs
and cache adjacency masks, components, degrees, search orders and twin data.
Prepare a candidate once for many hosts, and a host/complement pair once for
many candidates. The types are shareable between threads. Both sides must
have the same order (pad a smaller candidate with isolates); invalid packed
edges and stale legacy degree rows are rejected instead of silently used.
The old `tools` matcher functions remain compatibility wrappers.

`cull` prepares its library once; `ingraph-seek` prepares used entries lazily
and drops their prepared data when they expire. `ingraph-check` prepares
streamed hosts one at a time. `seek`, free-graph operations, and the learned
and neighbourhood repair loops retain their prepared candidate. Existence
queries no longer allocate a permutation just to return `true`.

Two-colour checks skip structurally impossible colours and try the denser
feasible colour first, with complement-first ties. This is only a speed
heuristic; a refuter still requires exact absence in both colours. The
packing check removes the known n=18 disconnected-host pathology, but does
not bound the cost of other subgraph searches or change soft time limits.

After 65,536 nodes of the fast static-order search, a difficult query gets
an independent 8,192-node trial with dynamic minimum-domain ordering and
forward checking. **Exhausting either budget does not mean absence.** If that
trial is also inconclusive, the original search resumes from its saved stack
without a cutoff or repeating its earlier work. Either search can return a
full witness or prove absence. This resolves the reported n=19 search-order
pathology, but does not promise bounded runtime for every subgraph query.

See [matcher notes and benchmarks](research/2026-11-09.md) for API examples,
measurements, and validation. No new campaign flags are required.

### Bounded-memory culling and proof runs

```sh
RAYON_NUM_THREADS=6 target/release/graphy-u256 cull 19 candidates.txt \
    --library-file refuters.txt --survivors --batch-size 4096
```

Use exactly one of `--library-file FILE` (`-f`) or `--library A,B,...` (`-l`).
The old positional library argument is no longer supported. Without
`--survivors` (`-s`), output is `candidate,Some(refuter)` or `candidate,None`.
The first refuter in library order is retained, independently of worker count.

Only one candidate batch and its results are buffered; the prepared library
is reused across batches. Input order and duplicates are preserved. Output
is flushed after every completed batch, even before input EOF. The default
batch is 131,072; smaller batches reduce output latency but can reduce throughput.
A slow query delays its batch, not an unlimited queue of buffered results.
Candidate totals use 64-bit counters and are updated as individual queries
complete, including within a batch; timed progress updates do not mean those
results have been flushed to stdout yet. `-` selects stdin for graph files.

For proof pipelines, use `set -o pipefail` and check every producer's exit
status. An empty/truncated output after an error is **not** a verified bound.
`proofs/19.sh [NEW_OUTPUT_DIRECTORY]` uses checked stages and `.partial` files,
refuses an existing output directory, and asserts that the final completed
filter is empty. It keeps internal labels throughout (filtering does not need
minimum-decimal labels), and leaves completed frontiers available for inspection.
It does not automatically resume an interrupted proof.
`proofs/common.sh`, used by `proofs/14.sh`, shares fresh-directory creation,
pipefail checking, and expected row-count checks. It requires a pipefail-capable
shell (e.g. Bash); unsupported shells fail before creating proof output.
Run these recipes from the repository root. A failed run's temporary directory
is diagnostic output, not a resumable or verified proof stage.

`scripts/refstat.sh CANDIDATES [SECONDS=60] [ORDER=19]` reads decimal refuters
on stdin. `GRAPHY_BINARY` selects the executable; `RAYON_NUM_THREADS` controls
workers. Counts explicitly distinguish complete scans from timeout prefixes;
failed commands are errors, not zero hits. Timeout-prefix counts are only lower
bounds, and should not be compared as if all refuters checked the same sample.
Each refuter line starts a timing interval; the final standalone timestamp
closes the last interval. It is intentionally retained.

See [the December successor report](research/2026-12-23.md) for the ownership
argument, memory/time comparisons, commit review, and suggested larger runs.

See [the November consolidation report](research/2026-11-26.md) for review
findings, measured comparisons, and the next ledger/proof-optimization steps.

### Orbital generation

Orbital generation streams without retaining emitted graphs. A useful
heuristic-library pipeline is:

```sh
python3 scripts/orbitals.py 14 32 45 --family all --max-orbits 25 --graph6 \
    | labelg -q | uniqg -cq > output/orbitals14.g6
```

`--family all` includes layered actions as well as cyclic ones; a smaller
orbit cap can therefore recover graphs requiring a higher cyclic cap. It
can still take a long time and is not exhaustive. `uniqg -c` trusts already
canonical input and uses SHA-256 fingerprints; for exact full-key comparisons
use `awk '!x[$0]++'` after `labelg`. Both deduplicators have growing memory
use, even though their output streams. They are not the exhaustive search's
visited-state implementation, which always uses exact packed graph keys.

### Resumable exhaustive orbital enumeration

`scripts/orbital_enum.py` covers the entire `cycle:4+4+4+4` family in 2,400
bounded batches, using 39,354,368 assignments before exact isomorphism and
complement deduplication. A separate SQLite library retains completed batches
and per-candidate checking progress. It needs nauty, not SAT. Only completion
of both generation and checking gives a family exclusion; partial runs do not.

See [the enumeration protocol and campaign commands](research/2026-10-27.md)
for the coverage argument, resuming the saved pilot, binary fingerprinting,
and reusing the library with additional candidates. Do not use a SAT ledger
as the enumeration database.

### Candidate-directed counterexample repair

`ingraph-repair` starts from host seeds (or random hosts), and permits both
adding and deleting edges. Its default `--method counted` minimizes the
**exact number of distinct monochromatic copies** of the candidate, with
tabu moves to leave local minima. It computes every one-edge score change
in one traversal of monochromatic and one-wrong-edge copies. Unlike `seek`,
this is a heuristic search, not an exhaustive universality test.

```sh
target/release/graphy ingraph-repair 14 output/batches/all14 \
    --seed-file output/somes-14.txt --free-seeds \
    --restarts 16 --seconds 10 --jobs 4 --rng-seed 20260926 \
    > output/repair14.csv 2> output/repair14.log
```

Budgets apply **per restart per candidate**. `--steps` caps flips; `--seconds 0`
disables the clock limit for reproducible step-limited traces. Seeds are
deduplicated up to isomorphism and complement, then relabelled at each restart.
`--free-seeds` prefers seeds avoiding the candidate in at least one colour,
falling back to the full pool if none do. Every fourth restart is random;
`--random-every 0` uses only supplied seeds. `--perturb k` changes exactly k
distinct edges before a walk. Default builds currently support n <= 16.

CSV output streams an `outcome` row per restart and stops that candidate after a hit.
`refuter` is filled **only** after both colours pass an exact absence check.
`saved_host` holds the best scored host for `counted`, the last host for
`learned`, or the seed for an unsuccessful `neighbourhood` search. Labels
are arbitrary, not minimum-decimal. `best_copies` is an exact score, not a
distance to a refuter; blank means no score was completed. `walk_seed` is
the derived internal RNG seed, not the original `--rng-seed` argument.
Clock limits are soft around exact existence calls; counted traversals
check the clock internally and discard incomplete counts.
For `counted`, `checks` is twice the number of attempted score evaluations,
plus two final absence checks on success; an interrupted evaluation may not
have reached its second colour. For `neighbourhood`, `flips` counts distinct
visited non-root states, not the distance of the final host from the seed.

Counted walks now default to `--moves all`: a flip need not touch a current
monochromatic copy. Improving single flips always do touch one, but allowing
other edges can make escape moves much cheaper. `--moves focused` retains
the old restriction. `--tabu` is the number of subsequent flips an edge is
excluded for, unless changing it would beat the walk's best score. `--noise`
is the probability of a random allowed single flip when the best allowed
single flip is non-improving; it is not a probability applied at every step.

`--pair-every 8` optionally scores **all pairs of distinct edges** at every
eighth non-improving decision. It chooses a pair only if its exact joint
delta beats the best allowed single flip, respecting tabu/aspiration. Pairs
equivalent to just relabelling or complementing the current host are skipped.
Both edges count against `--steps`. This costs an extra traversal through
two-wrong-edge copies; it is disabled by default (`--pair-every 0`), and can
reduce the number of flips substantially at the same wall-clock budget.
Pair choices consider all edges regardless of `--moves`.

`--penalty-every 1` enables experimental adaptive copy penalties. At each
weighted stall it increases the extra weight of up to `--penalty-batch 64`
distinct violated labelled copies **per colour**, by `--penalty-step 1`.
Moves minimize the exact raw delta plus the extra weighted delta. The memory
holds at most `--penalty-cap 4096` copy masks, with FIFO eviction; weights
are halved every `--penalty-decay 64` updates (zero disables decay). A copy
keeps its weight when satisfied, so returning to it becomes less attractive.
Penalty updates are cumulative non-improving decisions, not elapsed time.
This is a bounded heuristic, not a completeness guarantee. It currently
requires `--method counted --pair-every 0`, and is **off by default**.
Archives, tabu aspiration, `best_copies`, and the acceptance gate always use
the **unweighted** count. The same flags work in `refine_repair.py`.

`--archive 8 --archive-slack 32` keeps a bounded sample of distinct
isomorphism/complement classes within 32 copies of the best visited score.
Lower scores take priority; ties use a deterministic per-walk sampling rank.
The best host is always saved separately. Archive records have
`record=checkpoint`, `status=checkpoint`, and no `refuter`; their scores are
complete exact counts. They stream with the outcome when a restart finishes.
`--archive 0` restores outcome-only output. Canonicalization is used only to
compare classes, never to change a live walk's labels. Archive size does not
grow with walk length.

Use `record=outcome` when counting attempts or comparing flip totals.
Checkpoint/seed rows have zero timing and evaluation totals to avoid double
counting; an archive row's `flips` says when that host was first retained.
Diagnostics include `pair_evaluations`, `pair_moves`, `outside_moves`
(edge flips outside the current copy support), `best_step`, `penalty_updates`,
and `penalty_constraints` (final memory size, not an exact total copy count).

Continue from the best hosts **for each candidate**, without mixing them up:

```sh
python3 scripts/refine_repair.py output/repair14.csv \
    --candidates output/batches/all14 --keep 8 \
    --restarts 8 --seconds 30 --perturb 4 --jobs 4 \
    --rng-seed 20260927 > output/repair14-refined.csv 2> output/repair14-refined.log
```

Here `--keep` counts exact **isomorphism/complement classes**, not labelled
rows. The helper deduplicates before truncating, using
`graphy canon --internal-labels --complement` (ordinary `canon` is unchanged).
Selected input seeds are copied into the output as `record=seed`, so a later
short/perturbed run cannot silently discard the input's best checkpoint.
Pass multiple old CSVs to recover diversity that older runs discarded.
`--prepare-only` writes this selected pool (and any cross-hits), without
launching walks; the resulting CSV is directly resumable.
`--max-score` is an absolute copy-count ceiling on eligible seeds;
`--archive-slack` is a relative allowance within each new walk.

The helper schedules **individual restarts**, including for a single selected
`--candidate NUMBER`, so `--jobs 6` can use six cores in a focused campaign.
The Rust command itself still parallelizes candidates. `--restart-offset`
preserves restart identities when splitting a campaign, provided the seed
pool and other parameters stay fixed. Time-limited traces still depend on
machine load. The helper defaults to `--tabu 3 --noise 0.2`; the Rust command
retains defaults 7 and 0.3 respectively.

Selected input seeds, input certificates, and newly found witnesses are
checked against the other selected
candidates with the separate existence matcher. Cross-hits are emitted as
ordinary verified refutations with `record=cross-refutation`. Future jobs
for a refuted candidate are skipped; already running jobs finish (at most
`jobs-1` extra attempts). `--no-share` disables cross-checking. Neither
filtering nor sharing edits your survivor files.

Candidate-specific `free-close` outputs can be screened and imported too:

```sh
python3 scripts/free_close_seeds.py 14 --per-layer 32 --keep 16 --jobs 4 \
    --rng-seed 20260928 > output/free-close14-seeds.csv 2> output/free-close14-seeds.log
python3 scripts/refine_repair.py output/free-close14-seeds.csv \
    --keep 16 --restarts 4 --seconds 5 --perturb 0 --jobs 4 \
    > output/free-close14-repair.csv 2> output/free-close14-repair.log
```

The importer defaults to `output/runs14/F-*/found-*.csv`, restricted to
`output/batches/all14`. It samples each edge-count layer separately, dedups
exact isomorphism/complement classes, and **rechecks** both colour counts.
Only fully scored, genuinely F-free hosts are retained, ranked by total
copies; the old boolean column is not trusted as a certificate. `--per-layer 0`
scores all raw hosts; `--keep 0` exports all completed valid scores. The
default counting timeout is 0.25 seconds **per host**, not per candidate.
The `record=free-close` rows include original source paths and both colour
counts; their timing fields describe screening, not repair attempts.
Use a free-close-only input for a seed experiment: mixing it immediately
with low-scoring old checkpoints may discard every new seed at `--keep`.

For stand-alone exact scoring, without near-miss or flip-delta enumeration:

```sh
target/release/graphy ingraph-count 14 482968729600 HOSTS.txt --seconds 1 --jobs 4
```

The output has red, blue and total copy counts, or blank counts on timeout.
The budget is per host; zero disables it. Zero totals also pass the separate
absence matcher before receiving `status=refuted`. Parallel output order
is unspecified. Neither command claims that a low copy count is an edit
distance, nor that a maximum-density F-free host is necessarily a good seed.

Alternative methods:

- `--method learned` accumulates labelled-copy NAE constraints, then flips
  edges to repair that sampled bank. `--max-constraints` bounds memory;
  satisfying the bank is **not** success without the full absence checks.
- `--method neighbourhood --depth 4` branches on edges of actual surviving
  copies to search the whole radius-four edit ball. `--steps` now caps
  visited non-root states. `neighbourhood-exhausted` rules out only that
  ball, not all refuters; any other limit is inconclusive even within it.

Neither normal exhaustion nor a positive `best_copies` proves universality.
Independently check returned certificates with:

```sh
awk -F, 'NR == 1 || $4 == "refuted"' output/repair14-refined.csv > output/repair14-certs.csv
python3 research/verify_refutations.py output/repair14-certs.csv
```

The verifier intentionally rejects an empty certificate file. Controls,
measurements, near-misses, and longer-run suggestions are in
[the September 26 research note](research/2026-09-26.md). The archive,
escape-move and pair-scoring follow-up is in
[the September 27 note](research/2026-09-27.md). Adaptive penalties and
screening the old free-close seeds are covered in
[the September 28 note](research/2026-09-28.md).

### Incremental SAT block repair (optional)

`ingraph-sat` uses RustSAT **0.7.5**, pinned to its bundled **CaDiCaL 2.2.1**.
It is a separate experimental command; existing repair commands and default
builds do not require SAT. Building the optional feature needs C/C++ compilers
and **libclang** for bindgen, but no system CaDiCaL or Python SAT package.
If your shell already supplies a working libclang, use
`cargo build -r --features native,sat` directly. A fallback for the Nix toolchain:

```sh
nix-shell -p rustPlatform.bindgenHook --run 'env -u NIX_ENFORCE_NO_NATIVE cargo build -r --features native,sat'
```

The Nix hook supplies libclang and its header-search environment. Merely finding
the host system's libclang may fail when it is loaded by a Nix-built executable.
The explicit unset allows the requested `native` optimization; otherwise the Nix
compiler wrapper may discard `-march=native`. A correctly configured
`LIBCLANG_PATH` also avoids needing the temporary shell.
On other toolchains, install the normal libclang development package and use
`cargo build -r --features sat` (set `LIBCLANG_PATH` if it is not discovered).
`native` optimizes Nauty; optionally set `CXXFLAGS=-march=native` to also optimize
CaDiCaL for this CPU. Such binaries are not portable to older CPUs.

A focused example, using the two four-copy n=15 seeds:

```sh
python3 scripts/sat_repair.py research/repair15-seeds-2026-09-28-followup.csv \
    --candidate 105898625070080 --keep 2 --restarts 2 --jobs 2 \
    --blocks 8 --block-size 48 --seconds 5 --max-constraints 500000 \
    --rng-seed 20261002 > output/sat15.csv 2> output/sat15.log
```

The Python helper selects candidate-specific seeds and schedules independent
Rust processes. It accepts earlier repair CSVs and its own output. Within each
process, successive blocks share clauses and solver learning. Results flush
after every block. On Ctrl-C or SIGTERM the helper terminates its active children.
It does not automatically cross-check hits against other candidates.

Important parameter meanings:

- `--block-size K` frees K edges, fixing all other edges to a chosen seed.
  This is **not** a radius-K search: it explores all assignments of that particular
  edge subset. Zero frees all edges. Seeds are cycled across blocks.
  `--free-edges MASK` instead prescribes the exact decimal edge subset, useful
  for replaying a logged block or checking a known feasible repair region.
- `--block-mode directed` greedily hits current copies, then fills roughly half
  the block from their edge support and the remainder uniformly. It permits
  both colours to change. `random` samples the entire block uniformly.
- `--block-mode vertex --vertices R` frees **every edge incident to R selected
  vertices**, ignoring `--block-size`. The other n-R vertices retain their
  induced graph. Four vertices free 46/50/54 edges at n=14/15/16 respectively.
  The selector enumerates vertex subsets of the seed pool, deduplicates by
  isomorphism **and complementation of that fixed induced graph**, then shuffles
  the distinct classes. It tries at most one representative of each class per
  run, even after a timeout; additional restarts can revisit them. Without seeds,
  it makes one random seed for this catalogue. Catalogue preparation is outside
  the per-block timer.
- In vertex mode, `--max-vertices M` optionally expands an UNSAT region by one
  whole vertex, up to M. The failed-assumption core ranks vertices by the number
  of core edges they touch, with random tie-breaking. Each expansion keeps the
  anchor and labels, shares the solver, and consumes another block/time budget.
  Timeouts and other limits **do not** trigger expansion. A full core gives no
  vertex preference; this is not core minimization. Expanded classes are also
  deduplicated, and only one expansion branch is followed from each UNSAT region.
  `--blocks` caps **all attempts**, including expansions; a finite catalogue can
  finish sooner. Completion does not imply every larger region was explored.
- `--seconds` is **per block**, including oracle work, not per restart. The
  limit is cooperative/soft; setup and final independent existence checks are
  not hard-interruptible. Zero disables the clock; `--rounds` still bounds SAT calls.
- `--batch` caps distinct witnesses per colour per oracle call (default 64).
  A capped/interrupted traversal never supplies an exact copy count or absence
  claim. More witnesses strengthen the formula but cost memory and solver work.
- `--max-constraints` caps stored full copy masks, each producing two clauses.
  Hitting the cap stops that process. `--reset-every K` instead allows periodic
  fresh solvers, sacrificing accumulated learning. Default zero retains state
  in legacy mode; ledger mode defaults to one (a fresh solver per region).
  This is not a hard total-memory limit: SAT's internally learned clauses also
  use memory.
- `--restarts` in the helper starts fresh independent solver processes; `--jobs`
  bounds concurrency, including for a single candidate. `--restart-offset` and
  `--rng-seed` permit additional streams. `--relabel` diversifies seed labels;
  `--factor` enables optional bounded variable addition. Both default off.

All retained clauses describe **full labelled copies**, never clauses simplified
under a previous block's fixed edges. The fixed values are temporary assumptions.
The solver proposes a colouring, the graph oracle adds clauses for monochromatic
copies, and the loop repeats. A provisional SAT model is not itself a refuter.
Success also passes the separate existence matcher in both colours.

CSV statuses distinguish `refuted`, `block-unsat`, `time-limit`, `sat-limit`,
`round-limit`, and `constraint-limit`. `block-unsat` rules out only the printed
`start_host`/`free_edges` subcube. An unrestricted UNSAT result is deliberately
labelled `unrestricted-unsat-unverified`: this tool does **not** emit checked
universality proofs. Timeouts and resource limits establish no infeasibility.

`best_copies` refers only to fully counted hosts; a blank is unknown, not zero.
`saved_host` is the best such host (or the anchor if none was completely counted);
`last_host` records the last SAT proposal. `constraints` is cumulative per solver,
while `added_constraints`, times, rounds and search statistics are per block.
The exact solver signature, anchor, free-edge mask and failed-assumption variable
mask (`core_edges`) are logged. A failed core need not be minimal. An empty core
on UNSAT gives `unrestricted-unsat-unverified`, even in a restricted query.
Vertex mode adds `free_vertices` (a vertex bit mask), `fixed_core` (an internal
canonical key, compare only at the same remaining order), and `parent_block`
(the UNSAT block that triggered expansion, otherwise blank). Core keys are not
least-decimal forms or stable identifiers across canonicalizer versions.

For a single seed without the Python helper:

```sh
target/release/graphy ingraph-sat 15 105898625070080 \
    --seeds 4554531801452033082124616721190 --blocks 4 --block-size 40 \
    --seconds 5 --dump-dir output/sat-debug > output/sat-debug.csv
```

`--dump-dir` optionally saves the collected DIMACS clauses plus that block's
fixed-edge units for replay. Existing files are never overwritten. These files
are formulas, **not proof certificates**; satisfiability of a collected formula
does not imply absence of uncollected copies. With the helper each task gets its
own subdirectory. Audit any `refuted` rows with `research/verify_refutations.py`,
using the same CSV filtering command as for ordinary repair above.

Tests: `cargo test --features sat`, plus
`python3 -m unittest discover -s scripts -p 'test_sat*.py'` after a SAT-enabled
release build. The latter independently checks small returned graphs and
exhaustively checks dumped small CNFs. Experiments and follow-up recommendations
are recorded in [the October 2 note](research/2026-10-02.md).
Whole-vertex blocks, core-guided expansion, fresh-solver comparisons and the
complete two-vertex scans are in [the October 3 note](research/2026-10-03.md).

### Resumable vertex catalogues

Use `--ledger PATH` for larger campaigns. This adds a Python-stdlib SQLite
ledger; no new solver dependency. A region is identified by **host order,
candidate, fixed-core order, and the fixed induced graph up to isomorphism and
complementation**. It is not identified by the seed, labels, or restart number.
Candidates retain their decimal identifiers; the launcher does not deduplicate
isomorphic *candidate* identifiers.

Import completed old campaigns once (the originals are never changed):

```sh
python3 scripts/sat_repair.py --ledger output/sat-regions.sqlite \
    --import-only --import-csv output/sat14-vertex3-wide*.csv \
    output/sat15-vertex3-wide*.csv output/sat16-vertex3-wide*.csv
```

The ledger at that path has already been populated during the October 5 session,
including earlier October 3 vertex runs and recognizable prescribed-mask replays.
Imports derive the core again from `start_host` and `free_vertices`, validate
the free-edge mask, and canonicalize with the current executable. Prescribed
masks are also accepted if they are **exactly** a union of whole vertex stars;
other masks are counted and skipped. A malformed/truncated file rolls back its
entire import. Do not import files still being written. Identical file contents
are imported only once. New launcher CSVs additionally carry stable outcome
tokens, so reimporting them into the same ledger does not count attempts twice.
Legacy overlapping/repacked files can repeat attempt counts, but never multiply
distinct regions. Keep original CSVs and logs for the detailed evidence.

Register a larger seed catalogue and inspect the size **without running SAT**:

```sh
python3 scripts/sat_repair.py research/repair14-seeds-2026-09-28.csv \
    --ledger output/sat-regions.sqlite --candidates output/batches/all14 \
    --keep 32 --vertices 3 --blocks 0 --seconds 5 --jobs 5 --plan
```

`--plan` deliberately saves the catalogue. Then work directly from that ledger:

```sh
python3 scripts/sat_repair.py --ledger output/sat-regions.sqlite \
    --order 14 --candidates output/batches/all14 --vertices 3 --work new \
    --blocks 0 --seconds 5 --batch 8 --max-constraints 500000 --jobs 5 \
    --rng-seed 2026100503 \
    > output/sat14-ledger-new-1.csv 2> output/sat14-ledger-new-1.log
```

Use a fresh output filename each launch. Repeating this command uses remaining
**new** regions, not completed ones. To retry only interrupted/limited regions:

```sh
python3 scripts/sat_repair.py --ledger output/sat-regions.sqlite \
    --order 14 --candidates output/batches/all14 --vertices 3 --work retry \
    --blocks 0 --seconds 120 --rounds 100000 --batch 8 \
    --max-constraints 500000 --jobs 5 --chunk-size 1 --rng-seed 2026100504 \
    > output/sat14-ledger-retry-1.csv 2> output/sat14-ledger-retry-1.log
```

Ledger-mode protocol:

- `--work new` (default) selects never-completed attempts; `retry` selects regions
  with only inconclusive outcomes; `all` selects both. **None selects UNSAT.**
  Retrying means a fresh SAT search, not restoring a saved solver state. Change
  budgets/RNG deliberately; there is no automatic budget escalation.
- `--blocks B` caps **total scheduled regions per candidate**, across workers;
  zero selects all eligible regions. This differs from legacy mode's per-restart
  cap. `--jobs` changes concurrency, not coverage. `--chunk-size` defaults to 8:
  workers take disjoint small chunks, including when only one candidate remains.
  Use 1 for slow retries. A chunk's early exit leaves unattempted regions eligible.
- `--restarts` must be 1 (also the new default in legacy mode). For another pass
  use `--work retry`, not duplicated whole-catalogue restarts. `--reset-every`
  defaults to 1 in ledger mode. Optional clause reuse is confined to each chunk.
- Seed inputs add regions. With seed inputs, work is restricted to their selected
  candidates, but includes previously registered regions for those candidates.
  Without seed inputs, work comes from the ledger; use `--order`, `--candidates`,
  and/or repeated `--candidate` to select it. `--vertices` selects one region size.
  Fixed-size vertex mode is required; live `--max-vertices` expansion and arbitrary
  edge masks remain available **without** a ledger. Expanded old outcomes can
  still be imported and retried at their recorded size.
- A completed row is committed before it is emitted to CSV. Ctrl-C/SIGTERM stops
  and reaps children. A killed in-flight attempt has no completion record and
  remains eligible. Verified refutation cancels the candidate's other jobs and
  skips its remaining work. Other candidates are **not** automatically culled.
- CSV adds `campaign_id`, `region_id` (local to this ledger), and `chunk_id`.
  Native `block` is local to a chunk and native `restart` carries the chunk index.
  The database stores campaign settings, executable digest, statuses, attempt
  totals, provenance and refuters. Raw CSV retains detailed solver statistics.
  Rebuilding graphy re-canonicalizes stored cores before the next writable launch;
  internal Nauty labels are not assumed to be permanent identifiers.
  Do not replace/rebuild the selected executable while a campaign is running.
- Only one writable launcher may own a ledger; choose its `--jobs` accordingly.
  `python3 scripts/sat_repair.py --ledger output/sat-regions.sqlite --status`
  is a read-only snapshot and also works during an active campaign. Back up the
  database after the writer exits, or use SQLite's backup facility; do not copy
  just the main file while its WAL is active.
- UNSAT is trusted as a **local solver result**, not a checked proof or a claim
  that a candidate is universal. Imported refuters are rechecked with the separate
  existence matcher. Contradictory terminal outcomes fail loudly.

The launcher prints selected work and `regions × seconds` as a **soft summed
worker-time ceiling**, not a wall-clock prediction. The timer is still cooperative;
catalogue construction, startup, final checks and I/O are additional. For a bounded
pilot, set e.g. `--blocks 32`; for full coverage use 0 only after checking `--plan`.
The native plumbing is `ingraph-sat --list-regions` and `--region-file FILE`;
the latter reads explicit `anchor,vertex-mask` pairs, without a header, in order.

Imported coverage, the new n=16 results, measured next-run guidance, and the new
refuter's structure are in [the October 5 note](research/2026-10-05.md).

### Orbital-variable SAT (no fixed seed colours)

`scripts/orbital_sat.py` searches entire structured families, rather than
rewiring a block of a seed. Each cell of a partition of **all vertex pairs**
gets one Boolean colour variable. Usually cells are pair-orbits of a group;
selected exceptional vertices can have completely arbitrary neighbourhoods.
No edge-count or degree constraints are imposed. The existing RustSAT/CaDiCaL
2.2.1 backend and `--features native,sat` build suffice.

Every decoded SAT model is checked for a copy of the candidate in either
colour. Each discovered copy gives two clauses on the **set** of variables
its edges touch, forbidding both monochromatic assignments. Repeated variables
in a copy collapse to one literal. A reported refuter also passes the separate
existence matcher. `family-unsat-unverified` excludes **only that partition
family**, not all graphs, and is not a separately checked proof certificate.

Start with the small `triples` portfolio (the default if no family selector is
given). Use `--plan` first, then repeat without it to run:

```sh
python3 scripts/orbital_sat.py --order 14 --candidates output/batches/all14 \
    --ledger output/orbital-sat.sqlite --preset triples \
    --seconds 30 --jobs 5 --rng-seed 2026101401 --plan
python3 scripts/orbital_sat.py --order 14 --candidates output/batches/all14 \
    --ledger output/orbital-sat.sqlite --preset triples \
    --seconds 30 --jobs 5 --rng-seed 2026101401 \
    > output/orbital14-1.csv 2> output/orbital14-1.log
```

The October 14 experiments already have their own populated ledgers; see
[the experiment note](research/2026-10-14.md) for commands continuing those
without repeating completed exclusions.

Family selectors:

- `--template s3:4`: four aligned triples under a simultaneous S3 action;
  all remaining vertices are fixed singletons. This has 25/31/38 variables
  for n=14/15/16, respectively.
- `--template c3:4`: keep simultaneous rotation, drop the reflections.
- `--template s3:4/fixed`: split every pair touching a fixed singleton into
  an independent variable. For n=14 this has 41 variables. The structured
  12-vertex body remains, but the whole graph need not have any symmetry.
- `--template s3:4/0+3`: release the neighbourhoods of explicit vertices 0
  and 3 (zero-based labels). No edge colours are fixed anywhere.
- `--template cycle:4+4+2+2+2`: simultaneous rotation on the given cycles;
  cycle lengths must sum to n. `s4:3`, `c4:3`, and `d4:3` similarly describe
  aligned four-vertex layers with symmetric, cyclic, or dihedral action.
- `--preset triples`, `squares`, or `cyclic` can be repeated. The first two
  include a few controlled-exception choices. `cyclic` includes every cycle
  type, subject to the variable limits; it can make a much larger catalogue.
  `--min-variables`/`--max-variables` filter the **resulting** partitions
  after exceptions (default 0..64). Print the plan to see omissions/counts.
- `--preset klein`: all faithful Klein-four actions on the host vertices,
  up to group/vertex relabelling, filtered by the variable cap. This includes
  all combinations of 4-vertex orbits, the three kinds of 2-vertex orbit, and
  fixed vertices. At n=14 there are six action types with at most 30 variables,
  or eighteen with at most 35. No exceptions are added automatically.
- `--preset binary`: includes `klein`, plus rank-three binary translations
  with at most four non-singleton vertex orbits, and a bounded rank-four
  coordinate-projection portfolio with at most four such orbits. This is
  **not** a complete catalog of elementary-abelian actions. At n=14 it gives
  50/71/91 exact partitions at variable caps 25/30/35, respectively.
- `--template v4:3`: three regular four-vertex Klein-four blocks, with all
  remaining vertices fixed. At n=14 it has 28 variables; `v4:3/fixed` and
  `v4:3/0+4` apply the usual controlled exceptions.
- `--template xor:1.2.4+1.2+1`: shared binary translations on 8+4+2 vertices.
  Each `+` block gives independent **row masks**, separated by dots, in up
  to four global binary coordinates (masks 1..15). Thus `1`, `2`, and `3`
  mean the characters `a`, `b`, and `a XOR b`, not block sizes. A block with
  d rows has 2^d vertices; remaining vertices are fixed. These templates also
  accept `/fixed` or explicit vertex exceptions. See the
  [binary portfolio note](research/2026-11-01.md) for the construction,
  scope, test results, and longer campaign commands.
- `--partition-file FILE` accepts custom partitions: one nonzero decimal
  edge mask per line, disjoint, covering all pairs; blank/comment lines allowed.
  Explicit templates/files without a preset select only those families.

Bookkeeping and budgets:

- **Use a separate ledger from `sat_repair.py`.** The identity is the host
  order, decimal candidate, and complete sorted partition, not its display
  name. Exact duplicates are merged; isomorphic or overlapping families are
  not generally merged. Vertex-region CSVs cannot establish family exclusions.
- `--work new` schedules never-completed tasks; `retry` schedules unresolved
  ones; `all` schedules both. None retries family UNSAT or a refuted candidate.
  Repeat the family selectors when resuming; they filter the eligible work.
- Each task is one candidate/family pair, with a fresh solver and `--seconds`
  wall-time budget including witness collection. `--jobs` changes concurrency,
  not coverage. The plan reports the sum of task budgets and saves itself in
  SQLite, so redirecting its terminal output is optional.
- Retries start from scratch. Increase time and/or deliberately change
  `--rng-seed`; identical candidate/family/seed inputs reproduce the stream
  independently of scheduling. There is no implicit restart multiplication.
- Completed rows are committed before CSV output. Ctrl-C/SIGTERM reaps workers;
  an in-flight abort leaves the task eligible. A refutation skips that
  candidate's queued tasks; already running tasks may finish. Other candidates
  are not automatically cross-culled and candidate files are never modified.
- Plans, exact partitions, per-attempt parameters, executable SHA-256, and
  completed CSV rows are retained. `--status` reads the whole ledger without
  taking the writer lock; `--export-csv` recovers all completed rows. Only one
  writable launcher may use a ledger at once. Do not rebuild its binary during
  a running campaign. Separate ledgers allow concurrent campaigns.
  Status totals include historical tasks for refuted candidates; use `--plan`
  for the currently eligible count (those candidates are always skipped).
- `--dump-dir DIR` saves projected CNFs with the variable-to-edge mapping and
  a full graph-copy witness for every learned constraint. This is an audit
  artifact, not a saved solver or an UNSAT proof log. `last_copies` is blank
  unless the last oracle traversal completed; it is not an optimization score.

Native single-family plumbing is `graphy ingraph-orbital-sat N F --partition
FILE`. Tests: `cargo test -r --features native,sat` and
`python3 -m unittest discover -s scripts -p 'test_*families.py'` plus
`python3 -m unittest discover -s scripts -p 'test_orbital_sat.py'` after rebuilding.
They include all four-vertex candidates against exhaustive family search,
independent projected-CNF checks, exhaustive Klein-four action profiles,
full-group/Burnside checks, exception refinement, and interruption/resume.

## Some graphs

Here are numeric representations of some graphs mentioned in the
article:

| Graph | Number |
| :--- | ---: |
| 2 DUI | 1 |
| 3 DUI | 3 |
| 5 DUI | 13 |
| 6 DUI | 94 |
| 7 DUI | 1118 |
| 8 DUI | 3448 |
| 9X | 101752 |
| 9 DUI | 36280 |
| 9 DUI | 36216 |
| 9 DUI | 101736 |
| 9 DUI | 101744 |
| 10 DUI | 2202040 |
| 10 DUI | 6395248 |
| 11 DUI | 6732736 |
| 12 DUI | 816167872 |
| 13 DUI | 206974663616 |
| 13 DUI | 207515663232 |

### 14 DUI candidates

This historical candidate table predates several refutations. The
[October 14 search](research/2026-10-14.md) eliminated `482968729600`, reducing
the then-current 25-candidate pool to 24 survivors.

The two refutations found on 2026-09-17, generator commands, and further
mathematical observations are recorded in [the research report](research/2026-09-17.md).

| Graph | Vertices | Planar | \|⁠Sym⁠\| | ⊃ 11-DUI | ⊃ 12-DUI | ⊃ 2nd 13-DUI |
| ---: | ---: | :---: | ---: | :---: | :---: | :---: |
| 208052533120 | 10 | | 4 | 💎 | | |
| 208052598656 | 10 | | 4 | 💎 | | ✅ |
| 208069916672 | 10 | | 4 | 💎 | ✅ | |
| 208090921984 | 10 | | 2 | 💎 | ✅ | |
| 208095050752 | 10 | | 4 | 💎 | | |
| 209697274880 | 10 | | 1 | 💎 | ✅ | |
| 210234143744 | 10 | | 2 | 💎 | ✅ | |
| 35391346720704 | 11 | ✅ | 4 | | | |
| 35391348817856 | 11 | ✅ | 4 | | | |
| 35391350912960 | 11 | ✅ | 2 | | | |
| 35391350913984 | 11 | ✅ | 2 | | | |
| 35391361432512 | 11 | | 4 | 💎 | | |
| 35391363529600 | 11 | | 16 | | | |
| 35392164576128 | 11 | ✅ | 4 | | | |
| 35392424655744 | 11 | ✅ | 4 | | | |
| 35599401008000 | 11 | ✅ | 8 | | | |
| 105760090896320 | 11 | ✅ | 6 | | | |
| 105760090897344 | 11 | ✅ | 6 | | | |
| 105760090929024 | 11 | | 12 | | | |
| 105760090930048 | 11 | | 12 | | | |
| 105760095090560 | 11 | ✅ | 12 | | | |
| 105760105609088 | 11 | | 24 | | | |
| 105760642480000 | 11 | | 4 | | | |
| 105761168831296 | 11 | ✅ | 8 | | | |
