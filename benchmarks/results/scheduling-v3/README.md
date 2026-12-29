# Paired Artix KVM scheduling study

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

The same Artix kernel, workload definitions, CPU count, storage, and two-job cap were used for both policies in each pressure condition. Training happened on three separate boots per condition. Each evaluation run then used an independent snapshot from the matched trained image. All 180 measured boots passed the readiness and shutdown checks.

| Pressure | Static median | Adaptive median | Median paired gain | Approximate 95% bootstrap interval | Adaptive faster |
| --- | ---: | ---: | ---: | ---: | ---: |
| Idle | 493.5 ms | 454.5 ms | 39.5 ms | 36–41 ms | 30/30 |
| CPU | 727.5 ms | 663.5 ms | 49 ms | 13.5–90.5 ms | 23/30 |
| Storage | 501 ms | 464.5 ms | 38.5 ms | 33.5–44.5 ms | 29/30 |

The measured endpoint is full readiness of the synthetic workload from manager entry. Static remains the release default while representative desktop workloads and dynamic admission are pending. Host cache and background activity were uncontrolled. The [methodology](../../../docs/scheduling.md), configuration, full summary and [paired distribution](paired-differences.svg) accompany the per-boot serial logs.

On the same image, normal service smoke tests and two-boot archive tests passed, Dinit recovery booted, and a deliberately torn profile emitted a diagnostic and completed the workload using static scheduling. Recovery evidence · Dinit recovery · [Pilot attempts](pilots/README.md)

The current compiler sweep measured a 571,600-byte stripped binary with size optimization, fat LTO and panic abort, and 809,632 bytes with the baseline local toolchain settings. These are build measurements. The guest package retains its existing panic and optimization settings. [Build data](compiler/build.csv)
