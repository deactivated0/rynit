#![no_main]

use libfuzzer_sys::fuzz_target;
use rynit::config::{Graph, Unit};
use std::path::PathBuf;

fuzz_target!(|data: &[u8]| {
    let Ok(input) = std::str::from_utf8(data) else {
        return;
    };
    if let Some(specs) = input.strip_prefix("# graph\n") {
        let units = specs
            .split("\n---\n")
            .take(32)
            .map(|body| {
                let (name, contents) = body.split_once('\n')?;
                Unit::parse(name, contents, PathBuf::new()).ok()
            })
            .collect::<Option<Vec<_>>>();
        if let Some(units) = units {
            verify(units);
        }
    } else {
        for name in [
            "fuzz.service",
            "fuzz.target",
            "fuzz.mount",
            "fuzz.automount",
            "fuzz.socket",
            "fuzz.timer",
            "fuzz.path",
        ] {
            if let Ok(unit) = Unit::parse(name, input, PathBuf::new()) {
                verify(vec![unit]);
            }
        }
    }
});

fn verify(units: Vec<Unit>) {
    let Ok(graph) = Graph::compile(units) else {
        return;
    };
    let mut position = vec![usize::MAX; graph.units.len()];
    for (index, &compact_id) in graph.topo.iter().enumerate() {
        let id = usize::from(compact_id);
        assert_eq!(position[id], usize::MAX);
        position[id] = index;
    }
    for (id, place) in position.iter().enumerate() {
        let compact_id = u16::try_from(id).expect("compiled graph IDs fit in u16");
        assert_ne!(*place, usize::MAX);
        for &dependency in &graph.prerequisites[id] {
            let dependency = usize::from(dependency);
            assert!(position[dependency] < *place);
            assert!(graph.dependents[dependency].contains(&compact_id));
        }
        for &dependency in &graph.requires[id] {
            assert!(graph.prerequisites[id].contains(&dependency));
            assert!(graph.required_by[usize::from(dependency)].contains(&compact_id));
        }
        if let Some(target) = graph.trigger_target(id) {
            if graph.units[id].automount_spec().is_some() {
                assert!(graph.units[target].mount.is_some());
                assert!(graph.prerequisites[target].contains(&compact_id));
            } else {
                assert!(graph.units[target].kind.is_service());
            }
            assert!(graph.triggered_by(target).any(|watcher| watcher == id));
        }
        assert!(graph.rank[id] >= graph.units[id].cost_ms);
    }
}
