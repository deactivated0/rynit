//! Discover the cores reachable by this process at manager startup.

use rustix::thread::{self, CpuSet};
use std::fs;
use std::io::{self, Read};

const CPU_ROOT: &str = "/sys/devices/system/cpu";
const MAX_CPUS: usize = CpuSet::MAX_CPU;
type Mask = [bool; MAX_CPUS];

pub(super) fn cores() -> io::Result<usize> {
    let set = thread::sched_getaffinity(None).map_err(io::Error::from)?;
    let eligible: Mask = std::array::from_fn(|cpu| set.is_set(cpu));
    count_cores(&eligible, |cpu, value| {
        let mut path = format!("{CPU_ROOT}/cpu{cpu}/topology/");
        let prefix_len = path.len();
        path.push_str("core_cpus_list");
        let file = fs::File::open(&path).or_else(|error| {
            if error.kind() == io::ErrorKind::NotFound {
                path.truncate(prefix_len);
                path.push_str("thread_siblings_list");
                fs::File::open(&path)
            } else {
                Err(error)
            }
        })?;
        file.take(4097).read_to_string(value)?;
        if value.len() > 4096 {
            return Err(invalid());
        }
        Ok(())
    })
}

fn invalid() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        "invalid or incomplete core topology",
    )
}

fn count_cores(
    eligible: &Mask,
    mut siblings: impl FnMut(usize, &mut String) -> io::Result<()>,
) -> io::Result<usize> {
    let mut covered = [false; MAX_CPUS];
    let mut count = 0;
    let mut value = String::new();
    for (cpu, &allowed) in eligible.iter().enumerate() {
        if !allowed || covered[cpu] {
            continue;
        }
        value.clear();
        siblings(cpu, &mut value)?;
        let group = cpu_list(&value)?;
        if !group[cpu] {
            return Err(invalid());
        }
        for (saved, sibling) in covered.iter_mut().zip(group) {
            if *saved && sibling {
                return Err(invalid());
            }
            *saved |= sibling;
        }
        count += 1;
    }
    if count == 0 {
        return Err(invalid());
    }
    Ok(count)
}

fn cpu_list(value: &str) -> io::Result<Mask> {
    let mut cpus = [false; MAX_CPUS];
    for entry in value.trim().split(',') {
        let (first, last) = entry.split_once('-').unwrap_or((entry, entry));
        let first: usize = first.parse().map_err(|_| invalid())?;
        let last: usize = last.parse().map_err(|_| invalid())?;
        let range = cpus
            .get_mut(first..=last)
            .filter(|range| !range.is_empty())
            .ok_or_else(invalid)?;
        if range.iter().any(|&present| present) {
            return Err(invalid());
        }
        range.fill(true);
    }
    Ok(cpus)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_only_cores_intersecting_the_affinity_mask() {
        let eligible = cpu_list("2,5,7,11").unwrap();
        let mut queried = Vec::new();
        let result = count_cores(&eligible, |cpu, value| {
            queried.push(cpu);
            value.push_str(match cpu {
                2 => "0,2\n",
                5 => "5,7\n",
                11 => "11-12\n",
                _ => panic!("unexpected topology query for CPU {cpu}"),
            });
            Ok(())
        })
        .unwrap();
        assert_eq!(result, 3);
        assert_eq!(queried, [2, 5, 11]);
    }

    #[test]
    fn rejects_invalid_missing_or_overlapping_topology() {
        for bad in ["", "4-3", "4-1024", "2,,3", "0-1,1", "0-1-3", "-1"] {
            assert!(cpu_list(bad).is_err(), "accepted {bad:?}");
        }
        let eligible = cpu_list("0,2").unwrap();
        assert!(
            count_cores(&eligible, |_, value| {
                value.push('1');
                Ok(())
            })
            .is_err()
        );
        assert!(
            count_cores(&eligible, |cpu, value| {
                value.push_str(if cpu == 0 { "0,1" } else { "1,2" });
                Ok(())
            })
            .is_err()
        );
        assert!(
            count_cores(&eligible, |_, _| Err(io::Error::from(
                io::ErrorKind::NotFound
            )))
            .is_err()
        );
    }
}
