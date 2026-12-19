//! State canonicalization for the rook graph K8 □ K8.
//!
//! A state is an 8x8 visit-count matrix plus the rook's square (r0, c0).
//! The graph's automorphism group is S8 × S8 ⋊ Z2 (row permutations,
//! column permutations, transpose). This module maps every state to a
//! permuted matrix with the rook at (0, 0).
//!
//! Correctness guarantee: the output is ALWAYS a row/column permutation
//! (possibly transposed) of the input. Two states with the same key are
//! therefore isomorphic, and the DP counts are exact. The form is not
//! guaranteed to be fully canonical (two isomorphic states may get
//! different keys); that only costs speed, never correctness.

pub type Grid = [[u8; 8]; 8];

/// Rounds of invariant refinement (colour refinement / 1-WL).
const ROUNDS: usize = 2;

#[inline(always)]
pub fn mix(mut z: u64) -> u64 {
    z = z.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// Row and column invariants. A row key is unchanged by any column
/// permutation that fixes the rook's column (and symmetrically for
/// columns). Under transpose, row and column keys swap exactly.
#[inline]
fn invariants(g: &Grid, r0: usize, c0: usize) -> ([u64; 8], [u64; 8]) {
    let mut nz = [(0u8, 0u8, 0u8); 64];
    let mut n = 0usize;
    let mut rk = [0u64; 8];
    let mut ck = [0u64; 8];
    for r in 0..8 {
        for c in 0..8 {
            let v = g[r][c];
            if v != 0 {
                nz[n] = (r as u8, c as u8, v);
                n += 1;
                let inc = 1u64 << (5 * (v as u32 - 1)); // value histogram
                rk[r] += inc;
                ck[c] += inc;
            }
        }
    }
    for i in 0..8 {
        rk[i] |= (g[i][c0] as u64) << 20;
        ck[i] |= (g[r0][i] as u64) << 20;
    }
    rk[r0] |= 1 << 23;
    ck[c0] |= 1 << 23;
    for _ in 0..ROUNDS {
        let mut nr = [0u64; 8];
        let mut nc = [0u64; 8];
        for &(r, c, v) in &nz[..n] {
            let (r, c, v) = (r as usize, c as usize, v as u64);
            nr[r] = nr[r].wrapping_add(mix(ck[c] ^ (v << 56)));
            nc[c] = nc[c].wrapping_add(mix(rk[r] ^ (v << 56)));
        }
        for i in 0..8 {
            rk[i] = mix(rk[i] ^ nr[i].rotate_left(29));
            ck[i] = mix(ck[i] ^ nc[i].rotate_left(29));
        }
    }
    (rk, ck)
}

/// Stable insertion sort; returns true if the order changed.
#[inline(always)]
fn insertion_sort(idx: &mut [usize], key: &[u128; 8]) -> bool {
    let mut changed = false;
    for i in 1..idx.len() {
        let x = idx[i];
        let kx = key[x];
        let mut j = i;
        while j > 0 && key[idx[j - 1]] > kx {
            idx[j] = idx[j - 1];
            j -= 1;
        }
        if j != i {
            changed = true;
        }
        idx[j] = x;
    }
    changed
}

#[inline(always)]
fn signature(k: &[u64; 8], x0: usize) -> [u64; 8] {
    let mut s = [0u64; 8];
    s[0] = k[x0];
    let mut j = 1;
    for i in 0..8 {
        if i != x0 {
            s[j] = k[i];
            j += 1;
        }
    }
    s[1..].sort_unstable();
    s
}

#[inline]
fn orient(m: &Grid, r0: usize, c0: usize, rk: &[u64; 8], ck: &[u64; 8]) -> Grid {
    let mut ro = [0usize; 8];
    let mut co = [0usize; 8];
    ro[0] = r0;
    co[0] = c0;
    let (mut a, mut b) = (1, 1);
    for i in 0..8 {
        if i != r0 {
            ro[a] = i;
            a += 1;
        }
        if i != c0 {
            co[b] = i;
            b += 1;
        }
    }
    let mut key = [0u128; 8];
    for r in 0..8 {
        key[r] = (rk[r] as u128) << 32;
    }
    insertion_sort(&mut ro[1..], &key);
    // Alternately sort columns and rows by (invariant, full vector)
    // until a fixed point is reached.
    for _ in 0..4 {
        let mut kc = [0u128; 8];
        for j in 1..8 {
            let c = co[j];
            let mut t = 0u32;
            for i in 0..8 {
                t = (t << 3) | m[ro[i]][c] as u32;
            }
            kc[c] = ((ck[c] as u128) << 32) | t as u128;
        }
        let ch1 = insertion_sort(&mut co[1..], &kc);
        let mut kr = [0u128; 8];
        for i in 1..8 {
            let r = ro[i];
            let mut t = 0u32;
            for j in 0..8 {
                t = (t << 3) | m[r][co[j]] as u32;
            }
            kr[r] = ((rk[r] as u128) << 32) | t as u128;
        }
        let ch2 = insertion_sort(&mut ro[1..], &kr);
        if !ch1 && !ch2 {
            break;
        }
    }
    let mut out = [[0u8; 8]; 8];
    for i in 0..8 {
        for j in 0..8 {
            out[i][j] = m[ro[i]][co[j]];
        }
    }
    out
}

#[inline]
fn transpose(g: &Grid) -> Grid {
    let mut t = [[0u8; 8]; 8];
    for r in 0..8 {
        for c in 0..8 {
            t[c][r] = g[r][c];
        }
    }
    t
}

/// Reduce the state (g, rook at (r0, c0)) so that the rook sits at (0, 0).
#[inline]
pub fn canonical(g: &Grid, r0: usize, c0: usize) -> Grid {
    let (rk, ck) = invariants(g, r0, c0);
    let sr = signature(&rk, r0);
    let sc = signature(&ck, c0);
    match sr.cmp(&sc) {
        std::cmp::Ordering::Less => orient(g, r0, c0, &rk, &ck),
        std::cmp::Ordering::Greater => orient(&transpose(g), c0, r0, &ck, &rk),
        std::cmp::Ordering::Equal => {
            let a = orient(g, r0, c0, &rk, &ck);
            let b = orient(&transpose(g), c0, r0, &ck, &rk);
            if a <= b {
                a
            } else {
                b
            }
        }
    }
}

/// Pack the matrix into W u64 words, `bits` bits per cell.
#[inline]
pub fn pack<const W: usize>(g: &Grid, bits: u32) -> [u64; W] {
    let mut k = [0u64; W];
    let mut pos = 0u32;
    for r in 0..8 {
        for c in 0..8 {
            let v = g[r][c] as u64;
            let w = (pos / 64) as usize;
            let off = pos % 64;
            k[w] |= v << off;
            if off + bits > 64 {
                k[w + 1] |= v >> (64 - off);
            }
            pos += bits;
        }
    }
    k
}

#[inline]
pub fn unpack<const W: usize>(k: &[u64; W], bits: u32) -> Grid {
    let mask = (1u64 << bits) - 1;
    let mut g = [[0u8; 8]; 8];
    let mut pos = 0u32;
    for r in 0..8 {
        for c in 0..8 {
            let w = (pos / 64) as usize;
            let off = pos % 64;
            let mut v = k[w] >> off;
            if off + bits > 64 {
                v |= k[w + 1] << (64 - off);
            }
            g[r][c] = (v & mask) as u8;
            pos += bits;
        }
    }
    g
}
