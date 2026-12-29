//! Standalone microbenchmark for the bounded manager mount identity index.
//!
//! Run with `rustc -C opt-level=3 -C target-cpu=native` and compare the
//! pre-reserved sorted `Vec` with `BTreeMap` and `HashMap` at different sizes.

use std::alloc::{GlobalAlloc, Layout, System};
use std::collections::{BTreeMap, HashMap};
use std::hint::black_box;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Instant;

struct CountingAllocator;

static COUNT_ALLOCATIONS: AtomicBool = AtomicBool::new(false);
static ALLOCATION_COUNT: AtomicUsize = AtomicUsize::new(0);

// SAFETY: every operation is forwarded unchanged to the system allocator;
// the relaxed counter only observes calls and does not affect their pointers.
unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if COUNT_ALLOCATIONS.load(Ordering::Relaxed) {
            ALLOCATION_COUNT.fetch_add(1, Ordering::Relaxed);
        }
        // SAFETY: `layout` is forwarded unchanged to the system allocator.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: `ptr` and `layout` are forwarded unchanged to the allocator
        // that created the allocation.
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        if COUNT_ALLOCATIONS.load(Ordering::Relaxed) {
            ALLOCATION_COUNT.fetch_add(1, Ordering::Relaxed);
        }
        // SAFETY: `ptr`, `layout`, and `size` are forwarded unchanged.
        unsafe { System.realloc(ptr, layout, size) }
    }
}

#[global_allocator]
static ALLOCATOR: CountingAllocator = CountingAllocator;

type Measurement = (u128, u128, usize);

fn run_tree(keys: &[usize], rounds: usize) -> Measurement {
    ALLOCATION_COUNT.store(0, Ordering::Relaxed);
    COUNT_ALLOCATIONS.store(true, Ordering::Relaxed);
    let start = Instant::now();
    let mut map = BTreeMap::new();
    for &key in keys {
        map.insert(key, key as u128 + 1);
    }
    let insertion_ns = start.elapsed().as_nanos();
    let allocations = ALLOCATION_COUNT.load(Ordering::Relaxed);
    COUNT_ALLOCATIONS.store(false, Ordering::Relaxed);

    let start = Instant::now();
    let mut checksum = 0u128;
    for _ in 0..rounds {
        for &key in keys {
            checksum = checksum.wrapping_add(*map.get(&key).unwrap());
        }
    }
    black_box(checksum);
    (insertion_ns, start.elapsed().as_nanos(), allocations)
}

fn run_sorted_vec(keys: &[usize], rounds: usize) -> Measurement {
    ALLOCATION_COUNT.store(0, Ordering::Relaxed);
    COUNT_ALLOCATIONS.store(true, Ordering::Relaxed);
    let start = Instant::now();
    let mut entries = Vec::new();
    entries.try_reserve_exact(keys.len()).unwrap();
    for &key in keys {
        match entries.binary_search_by_key(&key, |(stored, _)| *stored) {
            Ok(index) => entries[index].1 = key as u128 + 1,
            Err(index) => entries.insert(index, (key, key as u128 + 1)),
        }
    }
    let insertion_ns = start.elapsed().as_nanos();
    let allocations = ALLOCATION_COUNT.load(Ordering::Relaxed);
    COUNT_ALLOCATIONS.store(false, Ordering::Relaxed);

    let start = Instant::now();
    let mut checksum = 0u128;
    for _ in 0..rounds {
        for &key in keys {
            let index = entries
                .binary_search_by_key(&key, |(stored, _)| *stored)
                .unwrap();
            checksum = checksum.wrapping_add(entries[index].1);
        }
    }
    black_box(checksum);
    (insertion_ns, start.elapsed().as_nanos(), allocations)
}

fn run_hash(keys: &[usize], rounds: usize) -> Measurement {
    ALLOCATION_COUNT.store(0, Ordering::Relaxed);
    COUNT_ALLOCATIONS.store(true, Ordering::Relaxed);
    let start = Instant::now();
    let mut map = HashMap::new();
    map.try_reserve(keys.len()).unwrap();
    for &key in keys {
        map.insert(key, key as u128 + 1);
    }
    let insertion_ns = start.elapsed().as_nanos();
    let allocations = ALLOCATION_COUNT.load(Ordering::Relaxed);
    COUNT_ALLOCATIONS.store(false, Ordering::Relaxed);

    let start = Instant::now();
    let mut checksum = 0u128;
    for _ in 0..rounds {
        for &key in keys {
            checksum = checksum.wrapping_add(*map.get(&key).unwrap());
        }
    }
    black_box(checksum);
    (insertion_ns, start.elapsed().as_nanos(), allocations)
}

fn median(mut values: Vec<u128>) -> u128 {
    values.sort_unstable();
    values[values.len() / 2]
}

fn main() {
    for size in [8usize, 32, 128, 512, 2048, 4096] {
        let keys = (0..size).rev().collect::<Vec<_>>();
        let rounds = (100_000usize / size).max(20);
        let mut results = [Vec::new(), Vec::new(), Vec::new()];
        for trial in 0..31 {
            let modes = if trial % 2 == 0 {
                [0, 1, 2]
            } else {
                [2, 1, 0]
            };
            for mode in modes {
                let measurement = match mode {
                    0 => run_tree(&keys, rounds),
                    1 => run_sorted_vec(&keys, rounds),
                    _ => run_hash(&keys, rounds),
                };
                results[mode].push(measurement);
            }
        }

        print!("n={size} rounds={rounds}");
        for (name, rows) in [
            ("tree", &results[0]),
            ("sorted_vec", &results[1]),
            ("hash", &results[2]),
        ] {
            print!(
                " {name}_insert_ns={} {name}_lookup_ns={} {name}_allocs={}",
                median(rows.iter().map(|row| row.0).collect()),
                median(rows.iter().map(|row| row.1).collect()),
                median(rows.iter().map(|row| row.2 as u128).collect()),
            );
        }
        println!();
    }
}
