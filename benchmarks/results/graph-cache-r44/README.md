# Precompiled graph A/B, Artix Rynit 0.1.0-44

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

This experiment checks whether loading Rynit's validated binary graph cache reduces manager-to-service-readiness time for a small console graph. Each pair boots the same four-vCPU, 4 GiB Artix image with the same three worker services; boot order alternates. The harness verifies `RYNIT_GRAPH_SOURCE compiled` for the cached variant and the text loader for the other. Thirty pairs completed in each disk layout with no failed attempts.

## Flattened image (primary)

| Metric | Compiled median | Text median | Paired median (compiled − text) | Paired 95% median-rank interval |
| --- | ---: | ---: | ---: | ---: |
| PID 1 entry to service readiness | 21.448 ms | 21.691 ms | +0.292 ms | −1.671 to +1.953 ms |
| PID 1 read calls at readiness | 2228 | 2266 | −38 | −38 to −38 calls |

The graph cache reliably removes 38 read calls in this fixture, but the readiness interval crosses zero and does not show a repeatable speed improvement. Keep text loading as the default for this workload; retain the cache as an optional feature for its deterministic syscall reduction and larger-graph evaluation. Thirty samples support P95 reporting, not P99. Full mean, minimum, maximum, standard deviation, P95, and pair distributions are in `flat/summary.json`; [paired plot](flat/distribution.svg).

## Layered image (secondary)

The initial exploratory run used a three-image QCOW2 backing chain and showed much larger host-time outliers. It is retained rather than discarded: compiled median 19.879 ms, text median 16.245 ms, paired median +2.500 ms, with a 95% interval from −0.317 to +7.989 ms. Both variants had individual readings above 100 ms. This image-layout run does not establish a cache effect and is not combined with the flattened result. Raw samples and configuration are preserved in `layered/`; [paired plot](layered/distribution.svg).

## Configuration and reproduction

Both runs used the Ryzen 5 3600 host, CachyOS kernel `7.3.4-1-cachyos`, QEMU 11.1.3/KVM, the same Artix kernel and initramfs (hashes in the configuration), four host-passthrough vCPUs, and 4096 MiB RAM. No host cache eviction was performed. The primary image was flattened, and the secondary run used a linked image chain. Raw per-attempt JSON and serial logs for all 120 boots are retained under `flat/raw/` and `layered/raw/`.

Build the comparison fixture with a current Artix lab image and Rynit package, then run the 30-pair experiment on a flattened copy:

```sh
RYNIT_LAB_STATE=$HOME/.cache/rynit-vm python3 vm/lab.py --timeout 180 deploy \
  --refresh-fixtures --compare-guest --compare-graph --linked \
  --base $HOME/.cache/rynit-vm/artix.sleep-cli-r44.qcow2 \
  --output $HOME/.cache/rynit-vm/artix.graph-r44.qcow2
RYNIT_LAB_STATE=$HOME/.cache/rynit-vm PYTHONPATH=vm python3 - <<'PY'
import lab
lab.run(["qemu-img", "convert", "-O", "qcow2",
         "$HOME/.cache/rynit-vm/artix.graph-r44.qcow2",
         "$HOME/.cache/rynit-vm/artix.graph-r44-flat.qcow2"])
PY
RYNIT_LAB_STATE=$HOME/.cache/rynit-vm python3 benchmarks/compare.py \
  --graph-cache --pairs 30 --timeout 90 \
  --image $HOME/.cache/rynit-vm/artix.graph-r44-flat.qcow2
```

The package and all report artifacts are covered by `SHA256SUMS`.
