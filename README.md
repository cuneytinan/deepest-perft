# deepest-perft

## The deepest node count ever computed on a chessboard\*: depth 151

```
8/8/8/8/8/8/8/7R w - - 0 1

d151 = 116234054552797114527260423996022826628585296080380272945051872446221542764062813456968252519374126309659760862093735286805678862873367863536821697065289927978678923783307264
```

\* One white rook on h1, an empty board, no opponent, no rules: just the
geometry of rook moves. Every square has exactly 14 moves, so the count at
depth d is 14^d. The full list d0–d151 is in
[`results/14_pow_d_d0_d151.txt`](results/14_pow_d_d0_d151.txt).

## Adding draw rules

Each rook move counts as one ply. A position is the rook's square (the side
to move never changes). d0 counts as the first visit to h1. A move that
reaches a square for the 3rd (B) or 5th (C) time is a draw: the node is
counted and the branch ends there.

| Variant | Rules | Exact up to | Nodes at d16 | Share of 14^16 |
|---|---|---|---|---|
| A | none | d151 | 2,177,953,337,809,371,136 | 100% |
| B | threefold repetition + 50-move rule (100 plies) | d16 | 1,670,385,096,687,191,640 | 76.7% |
| C | fivefold repetition + 75-move rule (150 plies, FIDE's automatic draws) | d16 | 2,173,862,337,900,346,660 | 99.8% |

* **B:** The tree starts to branch and thin out, and you need a disk-backed
  DP, but it's still tractable. d16 took about 8 minutes on a 2-core, 8 GB
  machine.
* **C:** Same method, just longer: about 14 minutes to d16.
* **C at d151:** Exactly **0**. The 75-move rule ends every line by ply 150.
  So the deepest node count with real draw rules is known exactly too. It's
  zero.

Full tables (total nodes, surviving branches, terminal draws, unique states,
time per depth) are in [`results/`](results/).

## What this shows

* The most computable node count in chess belongs to a lone rook on a
  rule-free board.
* The move-count rule is easy for a computer. It's just an outer layer: a
  depth cutoff (n > 100 or n > 150).
* Repetition is what makes it hard. A Zobrist hash normally tracks four
  things: side to move, castling rights, en passant and piece placement.
  Here three of them are constant and the fourth shrinks to a single 6-bit
  square index, so about 3.5 of the 4 are gone. It's still hard, because
  repetition makes the state the *history*, not the position: how many
  times each of the 64 squares has been visited.
* Symmetry helps a lot. The rook graph K8 □ K8 has 2 · 8! · 8! =
  3,251,404,800 automorphisms (row permutations × column permutations ×
  transpose), and d10's 266.6 billion nodes collapse to 46,556 states. But
  the state count still grows about 4× per ply and is estimated to peak
  around d63 at ~10^21, which is far beyond any disk. In practice, exact
  counts stop somewhere around d20.

## How it works

* Level-by-level DP over canonical states. A state is the 8×8 visit-count
  matrix, permuted so the rook sits at (0,0). The canonical form uses
  invariant refinement plus alternating lexicographic sorting, then takes
  the smaller of the two orientations (normal and transposed). The output is
  always a real permutation of the input, so the counts are exact.
* Disk-backed. Each depth is stored as 64 hash buckets, which doubles as a
  checkpoint. `--resume` continues from the last completed depth, and the
  buckets can be split across machines.
* Counts are `u128`, which is enough up to d33, with overflow checks.
  Variant A uses a small decimal bignum.

## Verification

* A matches the 14^d list exactly for d0–d151.
* B d0–d11 and C d0–d10 match independently computed values. B d12 was
  cross-checked with a separate Python implementation that uses a
  different canonical form.
* Every row satisfies `total[d] = 14 × surviving[d-1]` and
  `surviving + draws = total`.

## Run

```bash
cargo test --release
cargo run --release -- a                      # 14^d, d0–d151
cargo run --release -- b --budget-secs 1800   # threefold + 50-move
cargo run --release -- c --max-depth 16       # fivefold + 75-move
cargo run --release -- c --resume             # continue from the last checkpoint
```

Options: `--max-depth N`, `--budget-secs S`, `--workdir DIR`, `--out DIR`,
`--buckets N`, `--cache N`, `--keep-all`.

## License

MIT
