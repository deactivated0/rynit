# Rynit v54 versus Dinit, matched Artix console workload

This run used the current `0.1.0-54` Rynit package in an Artix x86_64 guest
and Dinit from the same guest image. QEMU 11.1.3/KVM used four host-passthrough
vCPUs and 4 GiB RAM on a Ryzen 5 3600 with the CachyOS 7.3.4-1 kernel. The
comparison alternated order over 30 pairs. All 30 pairs completed, with no
failed manager boots. The benchmark did not request shutdown and did not
measure graphical desktop readiness.

## Results

- Rynit reached the workload-ready marker 76.846 ms sooner at the paired
  median (`Rynit - Dinit`; 95% median-rank interval 57.374–96.004 ms sooner).
  Rynit was faster in 28 of 30 pairs.
- Serial-login readiness had no established winner: paired median 57.435 ms
  sooner for Rynit, with a 95% interval spanning 330.784 ms sooner to
  353.300 ms slower.
- Rynit's PID 1 PSS was 1,293.5 KiB lower at the paired median (95% interval
  1,290–1,335 KiB lower); RSS was 1,132 KiB lower.
- Rynit recorded 19 more PID 1 read calls at the paired median.

These results apply to this matched console VM workload and image chain. They
do not establish universal init-system performance, desktop readiness, or
gaming performance. Host cache state was uncontrolled. The complete raw
attempt records, serial traces, configuration, image-chain hashes and paired
summary are retained in `raw/`.
