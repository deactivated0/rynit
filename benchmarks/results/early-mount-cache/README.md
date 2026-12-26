# Early mount-table reuse

Rynit now reads the existing mount table once during early setup and refreshes it after mounting `/dev`, `/proc`, or `/sys`. Those mounts can expose or hide later mount targets. The manager still checks each target and mounts missing filesystems with its existing error handling. [Implementation](../../../crates/rynit/src/linux.rs)

The candidate `0.1.0-10` package and installed `0.1.0-9` executable ran on the same guest disk with alternating boot order. Each of two independent series completed all 30 pairs. The first series measured a median paired reduction of 4.25 ms from manager entry to the shared workload, and the repeat measured 3.56 ms. The timing distributions overlap and include outliers. The PID 1 read-call counter at workload readiness fell by a median of 42 calls in each series. This counter covers all PID 1 reads through that point. First series · Repeat series · [First plot](first-series/distribution.svg) · [Repeat plot](repeat-series/distribution.svg)

The package passed the guest smoke, native fstab, headless desktop and Dinit recovery checks. The candidate and reference executable hashes appear in the deployment trace. Host activity and filesystem caches were uncontrolled. The workload uses a shared pre-exec mount setup and a synthetic service graph. Package build · Executable hashes · Smoke · Fstab · Desktop · Dinit recovery

```sh
vm/lab.py --timeout 240 deploy --build-in-guest --linked \
  --base vm/state/artix.desktop.standalone.qcow2 \
  --output vm/state/artix.earlymounts.r10.qcow2
vm/lab.py --timeout 70 deploy --refresh-fixtures --compare-guest --linked \
  --compare-candidate vm/state/packages/artix.earlymounts.r10/rynit-0.1.0-10-x86_64.pkg.tar.zst \
  --base vm/state/artix.desktop.standalone.qcow2 \
  --output vm/state/artix.earlymounts.ab.qcow2
python benchmarks/compare.py --builds --pairs 30 --image vm/state/artix.earlymounts.ab.qcow2
```
