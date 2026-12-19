use deepest_perft::canon::{canonical, pack, unpack, Grid};
use deepest_perft::engine::{self, RunOpts, VAR_B, VAR_C};
use deepest_perft::pow14_strings;
use std::path::PathBuf;

fn tmp(name: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!("deepest_perft_test_{}_{}", name, std::process::id()));
    let _ = std::fs::remove_dir_all(&p);
    p
}

fn opts(max_depth: usize) -> RunOpts {
    RunOpts { max_depth, budget_secs: f64::INFINITY, buckets: 8, cache: 1 << 16, resume: false, keep_all: false }
}

#[test]
fn variant_a_matches_list() {
    let txt = include_str!("../results/14_pow_d_d0_d151.txt");
    let ours = pow14_strings(151);
    let mut n = 0;
    for line in txt.lines().filter(|l| !l.trim().is_empty()) {
        let (d, v) = line.split_once(':').unwrap();
        let d: usize = d.trim().trim_start_matches('d').parse().unwrap();
        assert_eq!(ours[d], v.trim(), "d{d}");
        n += 1;
    }
    assert_eq!(n, 152);
}

#[test]
fn variant_b_d0_d11() {
    let total: [u128; 12] = [
        1, 14, 196, 2744, 38416, 535080, 7419972, 102559548, 1413751332, 19438496784,
        266584714032, 3646258821072,
    ];
    let draws: [u128; 12] = [
        0, 0, 0, 0, 196, 5082, 94290, 1577310, 25287276, 396731496, 6137655384, 93869353368,
    ];
    let w = tmp("b");
    let h = engine::run::<2>(&VAR_B, &w, &opts(11), |_, _| {}).unwrap();
    for lv in &h {
        assert_eq!(lv.total, total[lv.depth], "B total d{}", lv.depth);
        assert_eq!(lv.draws, draws[lv.depth], "B draws d{}", lv.depth);
        assert_eq!(lv.surviving + lv.draws, lv.total);
    }
    assert_eq!(h.len(), 12);
    let _ = std::fs::remove_dir_all(&w);
}

#[test]
fn variant_c_d0_d10() {
    let total: [u128; 11] = [
        1, 14, 196, 2744, 38416, 537824, 7529536, 105413504, 1475789056, 20660508960,
        289226688324,
    ];
    let draws: [u128; 11] = [0, 0, 0, 0, 0, 0, 0, 0, 38416, 1459794, 35878878];
    let w = tmp("c");
    let h = engine::run::<3>(&VAR_C, &w, &opts(10), |_, _| {}).unwrap();
    for lv in &h {
        assert_eq!(lv.total, total[lv.depth], "C total d{}", lv.depth);
        assert_eq!(lv.draws, draws[lv.depth], "C draws d{}", lv.depth);
    }
    assert_eq!(h.len(), 11);
    let _ = std::fs::remove_dir_all(&w);
}

/// Tiny xorshift PRNG (keeps the crate dependency-free for tests).
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}

fn multiset(g: &Grid) -> Vec<u8> {
    let mut v: Vec<u8> = g.iter().flatten().copied().collect();
    v.sort();
    v
}

/// The canonical output must always be a permutation of the input (rook
/// at (0,0)), and isomorphic inputs should almost always share a key.
#[test]
fn canonical_is_valid_permutation() {
    let mut rng = Rng(0x9E3779B97F4A7C15);
    let mut same = 0;
    let n = 2000;
    for _ in 0..n {
        let mut g: Grid = [[0; 8]; 8];
        let k = 1 + rng.below(30);
        for _ in 0..k {
            let (r, c) = (rng.below(8) as usize, rng.below(8) as usize);
            if g[r][c] < 2 {
                g[r][c] += 1;
            }
        }
        let (r0, c0) = (rng.below(8) as usize, rng.below(8) as usize);
        g[r0][c0] = g[r0][c0].max(1);
        let a = canonical(&g, r0, c0);
        assert_eq!(a[0][0], g[r0][c0]);
        assert_eq!(multiset(&a), multiset(&g));
        // pack/unpack round trip
        assert_eq!(unpack::<2>(&pack::<2>(&a, 2), 2), a);
        assert_eq!(unpack::<3>(&pack::<3>(&a, 3), 3), a);
        // random isomorphic copy
        let mut pr: Vec<usize> = (0..8).collect();
        let mut pc: Vec<usize> = (0..8).collect();
        for i in (1..8).rev() {
            pr.swap(i, rng.below(i as u64 + 1) as usize);
            pc.swap(i, rng.below(i as u64 + 1) as usize);
        }
        let t = rng.below(2) == 1;
        let mut h: Grid = [[0; 8]; 8];
        for r in 0..8 {
            for c in 0..8 {
                let (rr, cc) = if t { (pc[c], pr[r]) } else { (pr[r], pc[c]) };
                h[rr][cc] = g[r][c];
            }
        }
        let (hr, hc) = if t { (pc[c0], pr[r0]) } else { (pr[r0], pc[c0]) };
        let b = canonical(&h, hr, hc);
        if a == b {
            same += 1;
        }
    }
    eprintln!("isomorphic copies with identical key: {}/{}", same, n);
    assert!(same * 10 >= n * 9);
}
