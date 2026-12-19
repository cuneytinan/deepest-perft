//! Disk-backed, level-by-level (BFS) dynamic programming.
//!
//! Each depth lives in `level_NNN/` as `(canonical_key, path_count)`
//! records split into `nb` buckets by key hash. That folder is also a
//! CHECKPOINT: the computation can resume from it, and buckets can be
//! handed to different machines.
//!
//! One step (d -> d+1):
//!  1. Expand: 14 moves from every state at depth d; each worker
//!     pre-aggregates in a local hash map and spills it to raw bucket
//!     files (`raw_NNN/`) when full.
//!  2. Merge: each raw bucket is aggregated on its own and written to
//!     `level_{d+1}/`. Peak memory = one bucket.

use crate::canon::{canonical, mix, pack, unpack, Grid};
use rayon::prelude::*;
use rustc_hash::FxHashMap;
use std::fs::{self, File};
use std::io::{self, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Instant;

#[derive(Clone, Copy, Debug)]
pub struct Cfg {
    pub name: &'static str,
    /// Highest visit count a square may hold; a move onto a square that
    /// already has this many visits is a repetition draw (terminal).
    pub max: u8,
    /// 50- / 75-move rule, in plies (one rook move = one ply).
    pub ply_limit: usize,
    /// Bits per cell when packing.
    pub bits: u32,
}

/// Threefold repetition + 50-move rule (100 plies). Visits 0..=2 -> 2 bits, 2 x u64.
pub const VAR_B: Cfg = Cfg { name: "b", max: 2, ply_limit: 100, bits: 2 };
/// Fivefold repetition + 75-move rule (150 plies). Visits 0..=4 -> 3 bits, 3 x u64.
pub const VAR_C: Cfg = Cfg { name: "c", max: 4, ply_limit: 150, bits: 3 };

#[derive(Clone, Debug, Default)]
pub struct Level {
    pub depth: usize,
    pub total: u128,
    pub surviving: u128,
    pub draws: u128,
    pub states: u64,
    pub secs: f64,
}

impl Level {
    pub fn to_line(&self) -> String {
        format!(
            "{},{},{},{},{},{:.3}",
            self.depth, self.total, self.surviving, self.draws, self.states, self.secs
        )
    }
    pub fn from_line(s: &str) -> Option<Level> {
        let p: Vec<&str> = s.trim().split(',').collect();
        Some(Level {
            depth: p.first()?.parse().ok()?,
            total: p.get(1)?.parse().ok()?,
            surviving: p.get(2)?.parse().ok()?,
            draws: p.get(3)?.parse().ok()?,
            states: p.get(4)?.parse().ok()?,
            secs: p.get(5)?.parse().ok()?,
        })
    }
}

pub fn level_dir(work: &Path, d: usize) -> PathBuf {
    work.join(format!("level_{:03}", d))
}

fn bucket_path(dir: &Path, b: usize) -> PathBuf {
    dir.join(format!("b{:04}.bin", b))
}

const fn rec_size(w: usize) -> usize {
    8 * w + 16
}

#[inline]
fn write_rec<const W: usize>(buf: &mut Vec<u8>, k: &[u64; W], v: u128) {
    for x in k {
        buf.extend_from_slice(&x.to_le_bytes());
    }
    buf.extend_from_slice(&v.to_le_bytes());
}

#[inline]
fn read_rec<const W: usize>(b: &[u8]) -> ([u64; W], u128) {
    let mut k = [0u64; W];
    for (i, x) in k.iter_mut().enumerate() {
        *x = u64::from_le_bytes(b[8 * i..8 * i + 8].try_into().unwrap());
    }
    let v = u128::from_le_bytes(b[8 * W..8 * W + 16].try_into().unwrap());
    (k, v)
}

#[inline]
fn bucket_of<const W: usize>(k: &[u64; W], nb: usize) -> usize {
    let mut h = 0x1234_5678u64;
    for &x in k {
        h = mix(h ^ x);
    }
    ((h >> 32) as usize) % nb
}

struct Local<const W: usize> {
    map: FxHashMap<[u64; W], u128>,
    draws: u128,
    moves: u128,
}

fn flush<const W: usize>(
    map: &mut FxHashMap<[u64; W], u128>,
    writers: &[Mutex<BufWriter<File>>],
) -> io::Result<()> {
    let nb = writers.len();
    let mut bufs: Vec<Vec<u8>> = vec![Vec::new(); nb];
    for (k, v) in map.drain() {
        write_rec(&mut bufs[bucket_of(&k, nb)], &k, v);
    }
    for (b, buf) in bufs.iter().enumerate() {
        if !buf.is_empty() {
            writers[b].lock().unwrap().write_all(buf)?;
        }
    }
    Ok(())
}

fn write_done(dir: &Path, lv: &Level) -> io::Result<()> {
    fs::write(dir.join("DONE"), lv.to_line() + "\n")
}

pub fn read_done(dir: &Path) -> Option<Level> {
    Level::from_line(&fs::read_to_string(dir.join("DONE")).ok()?)
}

/// d0: rook on h1, h1 visited once.
pub fn init_level<const W: usize>(cfg: &Cfg, work: &Path, nb: usize) -> io::Result<Level> {
    let dir = level_dir(work, 0);
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir)?;
    let mut g: Grid = [[0; 8]; 8];
    g[7][7] = 1; // h1
    let k = pack::<W>(&canonical(&g, 7, 7), cfg.bits);
    let mut bufs: Vec<Vec<u8>> = vec![Vec::new(); nb];
    write_rec(&mut bufs[bucket_of(&k, nb)], &k, 1);
    for (b, buf) in bufs.iter().enumerate() {
        fs::write(bucket_path(&dir, b), buf)?;
    }
    let lv = Level { depth: 0, total: 1, surviving: 1, draws: 0, states: 1, secs: 0.0 };
    write_done(&dir, &lv)?;
    Ok(lv)
}

/// level_d -> level_{d+1}
pub fn step<const W: usize>(
    cfg: &Cfg,
    work: &Path,
    d: usize,
    nb: usize,
    cache: usize,
) -> io::Result<Level> {
    let t0 = Instant::now();
    let rs = rec_size(W);
    let din = level_dir(work, d);
    let raw = work.join(format!("raw_{:03}", d + 1));
    let dout = level_dir(work, d + 1);
    let _ = fs::remove_dir_all(&raw);
    let _ = fs::remove_dir_all(&dout);
    fs::create_dir_all(&raw)?;
    fs::create_dir_all(&dout)?;

    // Move-count rule: no branch survives past the ply limit.
    if d + 1 > cfg.ply_limit {
        for b in 0..nb {
            fs::write(bucket_path(&dout, b), [])?;
        }
        let lv = Level { depth: d + 1, ..Default::default() };
        write_done(&dout, &lv)?;
        let _ = fs::remove_dir_all(&raw);
        return Ok(lv);
    }

    let writers: Vec<Mutex<BufWriter<File>>> = (0..nb)
        .map(|b| Ok(Mutex::new(BufWriter::with_capacity(1 << 20, File::create(bucket_path(&raw, b))?))))
        .collect::<io::Result<_>>()?;
    let nt = rayon::current_num_threads();
    let locals: Vec<Mutex<Local<W>>> = (0..nt)
        .map(|_| {
            Mutex::new(Local {
                map: FxHashMap::with_capacity_and_hasher(cache, Default::default()),
                draws: 0,
                moves: 0,
            })
        })
        .collect();

    // ---- 1) Expand ----
    (0..nb).into_par_iter().try_for_each(|b| -> io::Result<()> {
        let bytes = fs::read(bucket_path(&din, b))?;
        let ti = rayon::current_thread_index().unwrap_or(0);
        let mut guard = locals[ti].lock().unwrap();
        let loc = &mut *guard;
        for rec in bytes.chunks_exact(rs) {
            let (k, cnt) = read_rec::<W>(rec);
            let mut g = unpack::<W>(&k, cfg.bits);
            loc.moves += 14 * cnt;
            for t in 0..14usize {
                let (tr, tc) = if t < 7 { (0, t + 1) } else { (t - 6, 0) };
                let v = g[tr][tc];
                if v >= cfg.max {
                    loc.draws += cnt; // repetition draw: branch ends here
                    continue;
                }
                g[tr][tc] = v + 1;
                let nk = pack::<W>(&canonical(&g, tr, tc), cfg.bits);
                g[tr][tc] = v;
                *loc.map.entry(nk).or_insert(0) += cnt;
                if loc.map.len() >= cache {
                    flush(&mut loc.map, &writers)?;
                }
            }
        }
        Ok(())
    })?;
    let (mut moves, mut draws) = (0u128, 0u128);
    for l in &locals {
        let mut l = l.lock().unwrap();
        flush(&mut l.map, &writers)?;
        moves += l.moves;
        draws += l.draws;
    }
    drop(locals);
    for w in writers {
        w.into_inner().unwrap().flush()?;
    }

    // ---- 2) Merge bucket by bucket ----
    let parts: Vec<(u64, u128)> = (0..nb)
        .into_par_iter()
        .map(|b| -> io::Result<(u64, u128)> {
            let rp = bucket_path(&raw, b);
            let bytes = fs::read(&rp)?;
            fs::remove_file(&rp)?;
            let mut m: FxHashMap<[u64; W], u128> =
                FxHashMap::with_capacity_and_hasher(bytes.len() / rs / 2 + 16, Default::default());
            for rec in bytes.chunks_exact(rs) {
                let (k, v) = read_rec::<W>(rec);
                *m.entry(k).or_insert(0) += v;
            }
            drop(bytes);
            let mut out = Vec::with_capacity(m.len() * rs);
            let mut sum = 0u128;
            for (k, v) in &m {
                write_rec(&mut out, k, *v);
                sum = sum.checked_add(*v).expect("u128 overflow");
            }
            fs::write(bucket_path(&dout, b), &out)?;
            Ok((m.len() as u64, sum))
        })
        .collect::<io::Result<_>>()?;
    let states: u64 = parts.iter().map(|p| p.0).sum();
    let surviving: u128 = parts.iter().map(|p| p.1).sum();
    assert_eq!(surviving + draws, moves, "internal consistency error at d{}", d + 1);
    let _ = fs::remove_dir_all(&raw);
    let lv = Level {
        depth: d + 1,
        total: moves,
        surviving,
        draws,
        states,
        secs: t0.elapsed().as_secs_f64(),
    };
    write_done(&dout, &lv)?;
    Ok(lv)
}

pub struct RunOpts {
    pub max_depth: usize,
    pub budget_secs: f64,
    pub buckets: usize,
    pub cache: usize,
    pub resume: bool,
    pub keep_all: bool,
}

/// Find the deepest completed level.
pub fn last_done(work: &Path) -> Option<Level> {
    let mut best: Option<Level> = None;
    for e in fs::read_dir(work).ok()?.flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        if let Some(n) = name.strip_prefix("level_") {
            if n.parse::<usize>().is_ok() {
                if let Some(lv) = read_done(&e.path()) {
                    if best.as_ref().map_or(true, |b| lv.depth > b.depth) {
                        best = Some(lv);
                    }
                }
            }
        }
    }
    best
}

/// Main loop. `on_level` is called for every completed level.
pub fn run<const W: usize>(
    cfg: &Cfg,
    work: &Path,
    o: &RunOpts,
    mut on_level: impl FnMut(&Level, Option<&Level>),
) -> io::Result<Vec<Level>> {
    let start = Instant::now();
    let mut hist: Vec<Level> = Vec::new();
    let mut cur = match (o.resume, last_done(work)) {
        (true, Some(lv)) => lv,
        _ => {
            let _ = fs::remove_dir_all(work);
            fs::create_dir_all(work)?;
            let lv = init_level::<W>(cfg, work, o.buckets)?;
            on_level(&lv, None);
            lv
        }
    };
    hist.push(cur.clone());
    let mut prev_states: Option<u64> = None;
    while cur.depth < o.max_depth {
        // Estimate the next level's time: work ~ current number of states.
        let ratio = match prev_states {
            Some(p) if p > 0 => cur.states as f64 / p as f64,
            _ => 4.5,
        };
        let est = cur.secs * ratio;
        let elapsed = start.elapsed().as_secs_f64();
        if cur.secs > 0.5 && elapsed + est > o.budget_secs {
            eprintln!(
                "[{}] budget: d{} would take ~{:.0}s, {:.0}s left -> stopping",
                cfg.name,
                cur.depth + 1,
                est,
                o.budget_secs - elapsed
            );
            break;
        }
        let lv = step::<W>(cfg, work, cur.depth, o.buckets, o.cache)?;
        if !o.keep_all {
            let _ = fs::remove_dir_all(level_dir(work, cur.depth));
        }
        on_level(&lv, Some(&cur));
        prev_states = Some(cur.states);
        cur = lv;
        hist.push(cur.clone());
    }
    Ok(hist)
}
