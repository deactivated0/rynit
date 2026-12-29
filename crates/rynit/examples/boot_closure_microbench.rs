use rynit::config::{Graph, Unit};
use rynit::scheduler::try_boot_units;
use std::hint::black_box;
use std::io;
use std::path::PathBuf;
use std::time::Instant;

const UNITS: usize = 4096;
const PAIRS: usize = 31;
const CALLS_PER_SAMPLE: usize = 512;

fn make_graph(shape: &str, count: usize) -> io::Result<(Graph, usize)> {
    let names: Vec<_> = (0..count - 1)
        .map(|id| format!("bench-{id:04}.service"))
        .collect();
    let mut units = Vec::with_capacity(count);
    for name in &names {
        units.push(Unit::parse(
            name,
            "[Service]\nType=oneshot\nExecStart=/usr/bin/true\n",
            PathBuf::new(),
        )?);
    }

    let mut target = Unit::parse(
        "bench.target",
        "[Unit]\nDescription=Closure benchmark\n",
        PathBuf::new(),
    )?;
    match shape {
        "wide" => target.requires.extend(names.iter().cloned()),
        "chain" => {
            for id in 1..names.len() {
                units[id].requires.push(names[id - 1].clone());
            }
            target.requires.push(names[names.len() - 1].clone());
        }
        "small" => target.requires.push(names[0].clone()),
        _ => {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "unknown graph shape",
            ));
        }
    }
    units.push(target);
    let graph = Graph::compile(units)?;
    let target = graph
        .lookup("bench.target")
        .ok_or_else(|| io::Error::other("compiled graph lost benchmark target"))?;
    Ok((graph, target))
}

// This is the pre-change production traversal, retained as a comparison
// baseline. The candidate differs only in the queue's element width.
fn usize_queue(graph: &Graph, target: usize) -> io::Result<Vec<bool>> {
    let unit_count = graph.units.len();
    if target >= unit_count || graph.requires.len() != unit_count || graph.wants.len() != unit_count
    {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "invalid graph"));
    }
    let mut selected = Vec::new();
    selected
        .try_reserve_exact(unit_count)
        .map_err(io::Error::other)?;
    selected.resize(unit_count, false);
    let mut queue = Vec::new();
    queue
        .try_reserve_exact(unit_count)
        .map_err(io::Error::other)?;
    queue.push(target);
    selected[target] = true;
    while let Some(id) = queue.pop() {
        for &dependency in graph.requires[id].iter().chain(&graph.wants[id]) {
            let dependency = usize::from(dependency);
            if dependency >= unit_count {
                return Err(io::Error::new(io::ErrorKind::InvalidData, "invalid edge"));
            }
            if !selected[dependency] {
                selected[dependency] = true;
                queue.push(dependency);
            }
        }
    }
    Ok(selected)
}

fn u16_queue(graph: &Graph, target: usize) -> io::Result<Vec<bool>> {
    // Benchmark-only candidate: the production graph already stores IDs as
    // u16, but these extra conversions may cost time in large closures.
    let unit_count = graph.units.len();
    if target >= unit_count || graph.requires.len() != unit_count || graph.wants.len() != unit_count
    {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "invalid graph"));
    }
    let mut selected = Vec::new();
    selected
        .try_reserve_exact(unit_count)
        .map_err(io::Error::other)?;
    selected.resize(unit_count, false);
    let mut queue = Vec::new();
    queue
        .try_reserve_exact(unit_count)
        .map_err(io::Error::other)?;
    queue.push(u16::try_from(target).map_err(io::Error::other)?);
    selected[target] = true;
    while let Some(id) = queue.pop() {
        let id = usize::from(id);
        for &dependency_id in graph.requires[id].iter().chain(&graph.wants[id]) {
            let dependency = usize::from(dependency_id);
            if dependency >= unit_count {
                return Err(io::Error::new(io::ErrorKind::InvalidData, "invalid edge"));
            }
            if !selected[dependency] {
                selected[dependency] = true;
                queue.push(dependency_id);
            }
        }
    }
    Ok(selected)
}

fn sample<F>(graph: &Graph, target: usize, mut traverse: F) -> u128
where
    F: FnMut(&Graph, usize) -> io::Result<Vec<bool>>,
{
    let start = Instant::now();
    for _ in 0..CALLS_PER_SAMPLE {
        black_box(traverse(graph, target).expect("valid benchmark graph"));
    }
    start.elapsed().as_nanos() / CALLS_PER_SAMPLE as u128
}

fn median(values: &[u128]) -> u128 {
    let mut sorted = values.to_vec();
    sorted.sort_unstable();
    sorted[sorted.len() / 2]
}

fn median_signed(values: &[i128]) -> i128 {
    let mut sorted = values.to_vec();
    sorted.sort_unstable();
    sorted[sorted.len() / 2]
}

fn bootstrap_interval(values: &[i128], seed: u64) -> (i128, i128) {
    let mut state = seed.max(1);
    let mut bootstrapped = Vec::with_capacity(10_000);
    let mut sample = Vec::with_capacity(values.len());
    for _ in 0..10_000 {
        sample.clear();
        for _ in 0..values.len() {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            sample.push(values[(state as usize) % values.len()]);
        }
        bootstrapped.push(median_signed(&sample));
    }
    bootstrapped.sort_unstable();
    (bootstrapped[249], bootstrapped[9_749])
}

fn compare(shape: &str, count: usize) -> io::Result<()> {
    let (graph, target) = make_graph(shape, count)?;
    assert_eq!(usize_queue(&graph, target)?, u16_queue(&graph, target)?);
    assert_eq!(
        usize_queue(&graph, target)?,
        try_boot_units(&graph, target)?
    );
    for _ in 0..8 {
        black_box(usize_queue(&graph, target)?);
        black_box(u16_queue(&graph, target)?);
    }

    let (mut baseline, mut candidate) = (Vec::with_capacity(PAIRS), Vec::with_capacity(PAIRS));
    for pair in 0..PAIRS {
        let (old, new) = if pair % 2 == 0 {
            (
                sample(&graph, target, usize_queue),
                sample(&graph, target, u16_queue),
            )
        } else {
            let new = sample(&graph, target, u16_queue);
            let old = sample(&graph, target, usize_queue);
            (old, new)
        };
        baseline.push(old);
        candidate.push(new);
    }
    let old = median(&baseline);
    let new = median(&candidate);
    let differences: Vec<_> = baseline
        .iter()
        .zip(&candidate)
        .map(|(&old, &new)| new as i128 - old as i128)
        .collect();
    let paired_median = median_signed(&differences);
    let seed = shape.bytes().fold(count as u64, |seed, byte| {
        seed.wrapping_mul(31).wrapping_add(u64::from(byte))
    });
    let (low, high) = bootstrap_interval(&differences, seed);
    let faster = differences.iter().filter(|&&delta| delta < 0).count();
    println!(
        "{shape} graph ({count} units): usize queue={} ns/call; u16 queue={} ns/call; change={:+.2}%; paired u16-minus-usize median={paired_median:+} ns/call, 95% bootstrap interval [{low:+}, {high:+}], u16 faster in {faster}/{PAIRS} pairs",
        old,
        new,
        (new as f64 / old as f64 - 1.0) * 100.0,
    );
    Ok(())
}

fn main() -> io::Result<()> {
    println!("paired boot-closure microbenchmark: {PAIRS} pairs, {CALLS_PER_SAMPLE} calls/sample");
    compare("small", 64)?;
    compare("chain", UNITS)?;
    compare("wide", UNITS)?;
    println!(
        "queue reservation at {UNITS} units: usize={} bytes; u16={} bytes",
        UNITS * std::mem::size_of::<usize>(),
        UNITS * std::mem::size_of::<u16>(),
    );
    Ok(())
}
