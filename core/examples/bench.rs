//! Repeatable engine benchmark for listing, FFI marshaling, searching and sizing.
//!
//! Run with:
//!   cargo run --release --example bench
//! Or pass a directory to keep/reuse the generated fixture:
//!   cargo run --release --example bench -- /tmp/found-bench-fixture

use std::ffi::CString;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use found_core::ffi::{fd_list, fd_listing_entries, fd_listing_free, FdOrder};
use found_core::job::State;
use found_core::listing::{list, Order, SortBy};
use found_core::search::Search;
use found_core::size;

const FLAT_FILES: usize = 10_000;
const TREE_DIRS: usize = 100;
const TREE_FILES_PER_DIR: usize = 100;

fn main() {
    let custom_dir = std::env::args().nth(1).map(PathBuf::from);
    let owned = custom_dir.is_none();
    let root = custom_dir.unwrap_or_else(|| {
        std::env::temp_dir().join(format!("found-bench-{}", std::process::id()))
    });

    let flat = root.join("flat-10k");
    let tree = root.join("tree-10k");
    prepare_fixture(&flat, &tree);

    let order = Order { by: SortBy::Name, ascending: true, folders_first: true };
    let fd_order = FdOrder::default_name();

    // Warm up page/dentry cache and CPU frequency.
    let warm_count = list(&flat, false, order).expect("list flat").len();
    let _ = list(&flat, false, order).unwrap();
    println!("Fixture: flat={warm_count} visible entries, tree={} dirs x {} files", TREE_DIRS, TREE_FILES_PER_DIR);

    let list_times = measure_runs(7, || {
        let entries = list(&flat, false, order).unwrap();
        assert_eq!(entries.len(), warm_count);
    });
    report("list 10k (Rust)", &list_times);

    let c_flat = CString::new(flat.to_str().unwrap()).unwrap();
    let ffi_times = measure_runs(7, || unsafe {
        let mut err = 0;
        let listing = fd_list(c_flat.as_ptr(), false, fd_order, &mut err);
        assert!(!listing.is_null(), "fd_list failed: {err}");
        let mut count = 0;
        let ptr = fd_listing_entries(listing, &mut count);
        let slice = std::slice::from_raw_parts(ptr, count);
        // Simulate Swift reading entry names (parent dir is shared).
        let mut total_bytes = 0usize;
        for e in slice {
            let n = std::slice::from_raw_parts(e.name as *const u8, e.name_len as usize);
            total_bytes += n.len();
        }
        assert!(total_bytes > 0);
        fd_listing_free(listing);
    });
    report("fd_list + name read 10k", &ffi_times);

    let search_miss = measure_runs(5, || {
        let s = Search::start(&tree, "zzqx_never_matches", false);
        while !s.is_finished() {
            std::thread::sleep(Duration::from_micros(200));
        }
        assert_eq!(s.count(), 0);
    });
    report("search 10k tree (0 hits)", &search_miss);

    let search_hit = measure_runs(5, || {
        let s = Search::start(&tree, "informe", false);
        while !s.is_finished() {
            std::thread::sleep(Duration::from_micros(200));
        }
        assert!(s.count() >= 100);
    });
    report("search 10k tree (~1k hits)", &search_hit);

    let size_times = measure_runs(5, || {
        let state = State::default();
        let bytes = size::measure(&tree, &state).unwrap();
        assert!(bytes > 0);
    });
    report("size::measure 10k tree (1 big folder)", &size_times);

    if owned {
        let _ = fs::remove_dir_all(&root);
    }
}

fn prepare_fixture(flat: &Path, tree: &Path) {
    if !flat.exists() {
        fs::create_dir_all(flat).unwrap();
        for i in 0..FLAT_FILES {
            let name = match i % 20 {
                0 => format!("Informe Año {i:05}.pdf"),
                1 => format!("foto_{i:05}.png"),
                2 => format!("música_{i:05}.mp3"),
                3 => format!("codigo_{i:05}.rs"),
                _ => format!("archivo_{i:05}.txt"),
            };
            fs::write(flat.join(name), b"hello found").unwrap();
        }
        for i in 0..200 {
            fs::write(flat.join(format!(".oculto_{i:04}.txt")), b"hidden").unwrap();
        }
        fs::create_dir(flat.join("Carpeta A")).unwrap();
        fs::create_dir(flat.join("Carpeta B")).unwrap();
        let _ = std::os::unix::fs::symlink(flat.join("Carpeta A"), flat.join("Enlace Carpeta"));
        let _ = std::os::unix::fs::symlink("missing_target", flat.join("Enlace Roto"));
    }

    if !tree.exists() {
        fs::create_dir_all(tree).unwrap();
        for d in 0..TREE_DIRS {
            let sub = tree.join(format!("dir_{d:03}"));
            fs::create_dir_all(&sub).unwrap();
            for f in 0..TREE_FILES_PER_DIR {
                let name = if f % 10 == 0 {
                    format!("Informe Año {d}_{f}.pdf")
                } else {
                    format!("item_{d:03}_{f:03}.txt")
                };
                fs::write(sub.join(name), [b'x'; 64]).unwrap();
            }
        }
    }
}

fn measure_runs(runs: usize, mut f: impl FnMut()) -> Vec<Duration> {
    let mut times = Vec::with_capacity(runs);
    for _ in 0..runs {
        let t = Instant::now();
        f();
        times.push(t.elapsed());
    }
    times.sort();
    times
}

fn report(label: &str, sorted: &[Duration]) {
    let median = sorted[sorted.len() / 2];
    let min = sorted[0];
    println!("{label:<40} median {:>7.2} ms  (min {:>6.2} ms)", ms(median), ms(min));
}

fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1000.0
}
