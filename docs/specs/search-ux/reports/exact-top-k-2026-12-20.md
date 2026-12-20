# Exact selection from cached vectors · 2026-12-20

The daemon calls `hybrid::dense::top_k` for `DenseRows::Ready`. In the
previous implementation the full score array survived truncation. Selecting
50 of 20,000 hits retained 320,000 bytes for that array. The bounded version
retained 800 bytes. The vectors themselves occupy the same space as before.

## Paired measurements

Each cell shows the original full sort followed by the new selection.
Peak and retained bytes count live allocation requests during the call and
at return respectively. They exclude the input vectors and allocator overhead.
Timings are median milliseconds for cosine scoring and selection together.

| Rows | Dimensions | Fetch | Peak bytes | Retained bytes | Median ms |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 512 | 384 | 1000 | 16,384 → 8,192 | 8,192 → 8,192 | 0.125 → 0.121 |
| 2,048 | 384 | 50 | 65,536 → 800 | 32,768 → 800 | 0.488 → 0.490 |
| 2,048 | 2048 | 50 | 65,536 → 800 | 32,768 → 800 | 2.950 → 2.918 |
| 20,000 | 2048 | 50 | 640,000 → 800 | 320,000 → 800 | 29.620 → 29.025 |
| 20,000 | 2048 | 1000 | 640,000 → 16,000 | 320,000 → 16,000 | 29.736 → 29.352 |
| 20,000 | 64 | 50 | 640,000 → 800 | 320,000 → 800 | 0.820 → 0.479 |
| 200,000 | 64 | 50 | 6,400,000 → 800 | 3,200,000 → 800 | 10.385 → 4.894 |

At width 2048 the time difference was small. When all rows fit, pushing
every row into the heap added work. At 1,000 rows of width 384 and fetch
1,000 the heap-only trial took 0.269 ms versus 0.237 ms for full sort.
Direct scoring and in-place sorting took 0.237 ms on the final run.

## Method and limits

On Linux x86-64 (Ryzen 9 9950X), compile the selection functions from
`src/hybrid/dense.rs` at `e0180ab` and the K1 revision together with
`rustc 1.100.0 -O --edition=2024`. The isolated driver used the section
from `pub fn top_k` through `impl PartialOrd for Worst` verbatim in two
modules with a stub for the error type. All inputs were valid.

For each case start at `13_u32`, advance with wrapping arithmetic
`state = state * 1664525 + 1013904223`, and use
`((state >> 16) as i32 - 32768) as f32 / 32768.0` for each coordinate.
Generate the query first, then one `Arc<[f32]>` per ascending ID from zero.
Alternate execution order for one warm-up pair and eleven measured pairs.
Reset the high-water mark of a counting system allocator before each call.
Check result length, every ID and `f32::to_bits` for each pair. All agreed.

These are synthetic kernel measurements. They exclude database access,
embedding, ANN, RRF and reranking. Larger cases force an exact scan even
where a healthy daemon could select ANN. No process RSS, service latency
or new planner threshold follows from these results.

Run the repository regressions with
`cargo test --locked --features cli-full --lib cached_top_k`.
