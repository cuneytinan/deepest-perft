use deepest_perft::engine::{self, Cfg, Level, RunOpts, VAR_B, VAR_C};
use deepest_perft::pow14_strings;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::time::Instant;

fn usage() -> ! {
    eprintln!(
        "usage: deepest-perft <a|b|c> [--max-depth N] [--budget-secs S] [--workdir DIR]\n\
         \x20                     [--buckets N] [--cache N] [--resume] [--keep-all] [--out DIR]"
    );
    std::process::exit(2)
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 2 {
        usage();
    }
    let variant = args[1].as_str();
    let mut max_depth: Option<usize> = None;
    let mut budget = f64::INFINITY;
    let mut workdir = PathBuf::from("work");
    let mut outdir = PathBuf::from(".");
    let mut buckets = 64usize;
    let mut cache = 4_000_000usize;
    let mut resume = false;
    let mut keep_all = false;
    let mut i = 2;
    while i < args.len() {
        let val = |i: usize| args.get(i + 1).cloned().unwrap_or_else(|| usage());
        match args[i].as_str() {
            "--max-depth" => { max_depth = Some(val(i).parse().unwrap()); i += 1; }
            "--budget-secs" => { budget = val(i).parse().unwrap(); i += 1; }
            "--workdir" => { workdir = val(i).into(); i += 1; }
            "--out" => { outdir = val(i).into(); i += 1; }
            "--buckets" => { buckets = val(i).parse().unwrap(); i += 1; }
            "--cache" => { cache = val(i).parse().unwrap(); i += 1; }
            "--resume" => resume = true,
            "--keep-all" => keep_all = true,
            _ => usage(),
        }
        i += 1;
    }
    fs::create_dir_all(&outdir).unwrap();

    if variant == "a" {
        let n = max_depth.unwrap_or(151);
        let csv = outdir.join("results_variant_a.csv");
        let mut f = fs::File::create(&csv).unwrap();
        writeln!(f, "depth,total_nodes,surviving,terminal_draws").unwrap();
        for (d, s) in pow14_strings(n).iter().enumerate() {
            writeln!(f, "{},{},{},0", d, s, s).unwrap();
        }
        println!("Variant A: d0..d{} -> {}", n, csv.display());
        return;
    }
    let cfg: Cfg = match variant {
        "b" => VAR_B,
        "c" => VAR_C,
        _ => usage(),
    };
    let opts = RunOpts {
        max_depth: max_depth.unwrap_or(cfg.ply_limit + 1),
        budget_secs: budget,
        buckets,
        cache,
        resume,
        keep_all,
    };
    let work = workdir.join(cfg.name);
    let csv = outdir.join(format!("results_variant_{}.csv", cfg.name));
    if !resume || !csv.exists() {
        fs::write(
            &csv,
            "depth,total_nodes,surviving,terminal_draws,unique_states,branching_factor,seconds\n",
        )
        .unwrap();
    }
    println!(
        "Variant {} | threads={} | buckets={} | cache={} | workdir={}",
        cfg.name.to_uppercase(),
        rayon::current_num_threads(),
        buckets,
        cache,
        work.display()
    );
    let t0 = Instant::now();
    let on_level = |lv: &Level, prev: Option<&Level>| {
        let bf = prev
            .filter(|p| p.total > 0)
            .map(|p| lv.total as f64 / p.total as f64)
            .unwrap_or(f64::NAN);
        println!(
            "{} d{:>2} | total={} | surviving={} | draws={} | states={} | bf={:.4} | step={:.2}s | elapsed={:.1}s",
            cfg.name.to_uppercase(),
            lv.depth,
            lv.total,
            lv.surviving,
            lv.draws,
            lv.states,
            bf,
            lv.secs,
            t0.elapsed().as_secs_f64()
        );
        let mut f = OpenOptions::new().append(true).open(&csv).unwrap();
        writeln!(
            f,
            "{},{},{},{},{},{},{:.3}",
            lv.depth,
            lv.total,
            lv.surviving,
            lv.draws,
            lv.states,
            if bf.is_nan() { String::new() } else { format!("{:.6}", bf) },
            lv.secs
        )
        .unwrap();
        f.sync_data().unwrap();
    };
    let res = match cfg.bits {
        2 => engine::run::<2>(&cfg, &work, &opts, on_level),
        _ => engine::run::<3>(&cfg, &work, &opts, on_level),
    };
    if let Err(e) = res {
        eprintln!("error: {e}");
        std::process::exit(1);
    }
}
