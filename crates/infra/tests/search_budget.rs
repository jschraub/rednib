//! Opt-in workload driven by checks/search_budget.py in an isolated home.
use rednib_core::comparison::Commit;
use rednib_infra::repository::{Stop, Store};
use std::{path::Path, time::Instant};

#[test]
#[ignore = "requires the 16,384-file disposable cache"]
fn search_budget() {
    let root = std::env::var("REDNIB_BENCH_ROOT").unwrap();
    let store = Store::new(Path::new(&root), "work", "sam", "org/ui").unwrap();
    let head = Commit::try_from(std::env::var("REDNIB_BENCH_HEAD").unwrap()).unwrap();
    let needle = std::env::var("REDNIB_BENCH_NEEDLE").unwrap();
    let samples = std::env::var("REDNIB_BENCH_COUNT")
        .unwrap()
        .parse::<usize>()
        .unwrap();
    let stop = Stop::default();
    for i in 0..=samples {
        for (case, query, expected) in [
            ("unique", needle.as_str(), 1),
            ("absent", "NO_SUCH_CONSTANT", 0),
            ("many", "pub const VALUE_0:", 10_000),
        ] {
            let start = Instant::now();
            let files = store.search(&head, query, &stop).unwrap();
            let elapsed = start.elapsed().as_secs_f64() * 1000.;
            assert_eq!(files.len(), expected);
            if expected == 1 {
                assert_eq!(files[0].path, "data/module000/source031.rs");
            }
            for file in files {
                assert_eq!(file.lines.len(), 1);
                assert_eq!(file.lines[0].after, Some(1));
                assert!(file.lines[0].text.contains(query));
            }
            if i > 0 {
                println!("sample {case} {elapsed}");
            }
        }
    }
}
