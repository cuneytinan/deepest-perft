//! A lone rook on an empty 8x8 board: exact, level-by-level node counts
//! of the game tree, with and without repetition / move-count draw rules.

pub mod canon;
pub mod engine;

/// Variant A (no rules): decimal strings of 14^d for d = 0..=n.
/// A tiny base-10^9 bignum; heap use is irrelevant here.
pub fn pow14_strings(n: usize) -> Vec<String> {
    const BASE: u64 = 1_000_000_000;
    let mut limbs: Vec<u64> = vec![1];
    let mut out = Vec::with_capacity(n + 1);
    for _ in 0..=n {
        let mut s = limbs.last().unwrap().to_string();
        for l in limbs.iter().rev().skip(1) {
            s.push_str(&format!("{:09}", l));
        }
        out.push(s);
        let mut carry = 0u64;
        for l in limbs.iter_mut() {
            let x = *l * 14 + carry;
            *l = x % BASE;
            carry = x / BASE;
        }
        if carry > 0 {
            limbs.push(carry);
        }
    }
    out
}
