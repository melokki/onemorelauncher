//! Synthetic, repeatable core-only filtering benchmark (no GUI or filesystem scan).
use oml_core::{Application, Search};
use std::{hint::black_box, path::PathBuf, time::Instant};

fn main() {
    let mut search = Search::default();
    let names = ["Ghostty", "Firefox", "Zed", "Visual Studio Code", "Activity Monitor", "Calendar", "GitHub Desktop", "System Settings"];
    let applications = (0..256).map(|i| Application {
        name: format!("{} {i}", names[i % names.len()]),
        description: "Desktop application".into(),
        keywords: "editor terminal browser".into(),
        path: PathBuf::from(format!("/synthetic/{i}.app")),
    }).collect();
    search.replace_catalogue(applications);
    // Include a populated usage history in the benchmark.
    for i in 0..128 {
        assert!(search.record_launch(&PathBuf::from(format!("/synthetic/{i}.app"))));
    }
    let queries = ["gsty", "fire", "vsc", "act mon", "github", "settings", "editor", "no-match", ""];
    // Warm up the matcher and allocator before collecting samples.
    for query in queries { search.set_query(query.into()); }
    let mut samples = Vec::with_capacity(900);
    for _ in 0..100 {
        for query in queries {
            let start = Instant::now();
            search.set_query(black_box(query).into());
            let _ = black_box(search.result_count());
            samples.push(start.elapsed().as_secs_f64() * 1000.0);
        }
    }
    samples.sort_by(f64::total_cmp);
    let percentile = |p: usize| samples[(samples.len() * p).div_ceil(100) - 1];
    println!("256 synthetic applications · 128 usage entries · {} samples", samples.len());
    println!("min {:.3} ms · median {:.3} ms · p95 {:.3} ms · max {:.3} ms", samples[0], percentile(50), percentile(95), samples[samples.len() - 1]);
}
