# Current-source Artix desktop session validation

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

The current-source Artix image from the [package build and runit benchmark](../matched-runit-current-source-r1/README.md) was extended in a disposable linked QCOW2 with Labwc, Wayland utilities, PipeWire, PipeWire Pulse, WirePlumber, polkit/polkit-gnome, SDDM, Xorg, and the VESA test driver. The desktop guest setup and authenticated session ran with four vCPUs and 4 GiB under QEMU/KVM; all graphical tests are headless/software-backed.

## Session result

The serial-login test rejected an incorrect password, authenticated the lab user, launched a D-Bus session, and reached the desktop readiness marker. PipeWire, WirePlumber, the polkit agent, Labwc, session D-Bus, and the user Rynit manager were observed as live processes. The session then completed user-manager shutdown and logout; QEMU exited 0.

| Measurement | Result |
|---|---:|
| Desktop-ready marker after VM start | 4,504 ms |
| User-manager readiness | 33 ms |
| Aggregate desktop process RSS | 85,980 KiB |
| Aggregate desktop process PSS | 52,995 KiB |
| Aggregate desktop process threads | 24 |
| User-manager teardown | 7.8 ms |

A separate boot of the same desktop-enabled image reached the preserved Dinit recovery marker and serial login (QEMU status 0). The raw JSON results and serial transcripts are in `raw/`; SHA-256 sums cover every retained raw file. `desktop-input-SHA256SUMS` records the desktop setup/session harness inputs. The source package build inputs and seven Artix packages are retained in the linked current-source runit report.

This validates process and protocol readiness in a headless session. It does not validate rendered visual output, a physical seat/GPU, Radeon behavior, gaming, frame times, or input latency.

## SDDM greeter and recovery

The refreshed source-built desktop fixture also passed the display-manager greeter test. Rynit activated `graphical.target`; SDDM (PID 308), `sddm-greeter-qt6` (PID 365), and Xorg (PID 322) were live when the readiness marker was emitted 1,987 ms after VM start. The guest then shut down cleanly: root was read-only, no managed mounts remained, and QEMU exited 0. The test uses QEMU's standard virtual VGA without a host display backend and does not capture or assess the rendered greeter.

Dinit recovery was rerun on this refreshed image and reached its recovery marker and serial login (QEMU exit 0; 2,109 ms to the marker). The refreshed desktop session test initially exposed an interleaved serial-output parser issue; after fixing the host parser and adding a regression test, the same image passed with the metrics above. The failed parser attempt remains in `raw/`; only the corrected successful run is summarized here. Raw results and serial transcripts are retained in `raw/` and included in `SHA256SUMS`.

## Gaming session lifecycle

The current-source desktop guest also passed `desktop-gaming`: gaming mode was enabled, the performance profile launched a Wayland session probe inside its per-game cgroup, and the probe observed CPU weight `300` and I/O weight `default 200`. Rynit removed the game cgroup and stopped the on-demand broker before gaming mode was disabled; desktop teardown and QEMU shutdown then completed successfully (QEMU exit 0). This verifies launch integration, configured cgroup weights, and cleanup in the headless lab session. It is not an FPS, frame-time, GPU, power, or input-latency measurement. The raw trace and JSON are in `raw/`.

The same refreshed image passed the complete PID 1 smoke target and ordered shutdown: manager initialization was 14 ms, the smoke target became ready 19 ms after manager start, root was remounted read-only, no managed mounts remained, and QEMU exited 0. The retained smoke JSON and serial trace are checksummed in `raw/`.

## Persistent logging

The current-source image passed the two-boot persistent-logging test. The first boot verified recovery from a read-only archive, logger ENOSPC handling and recovery, and logging after a full guest-root filesystem; the second boot verified previous-boot reads, vacuuming, and writer-crash recovery. Both boots completed clean shutdown with root read-only and zero managed mounts (QEMU exit 0). The isolated fixture setup and both boot JSON/serial records are checksummed in `raw/`; `logging-input-SHA256SUMS` identifies the current harness inputs. This validates the disposable guest scenarios, not physical power-loss durability or storage endurance.

The historical logging rerun placed its QCOW2 overlay under `/tmp` because Games2 lacked the required space. The current harness rejects off-Games2 scratch paths before creating files and stops if Games2 lacks its space reserve. An earlier unpaired run on the full workspace had substantially longer reported manager-init times, so those timings are retained separately and are not used as a performance comparison.

Three earlier greeter attempts failed in the test harness while checking SDDM's executable path or process `comm` string. The package uses executable naming that made those identity assertions invalid. The final check instead confirms a live SDDM main PID from the service manager and finds the greeter and Xorg by their running command lines. All failed traces remain in `raw/`; none is counted as a successful test.

## Reproduction

First build the current-source Artix image using the linked [package build procedure](../matched-runit-current-source-r1/README.md), then run:

```sh
RYNIT_LAB_STATE=vm/state python3 vm/lab.py deploy \
  --refresh-fixtures --desktop-guest --linked \
  --base vm/state/artix-current-runit-v54.qcow2 \
  --output vm/state/artix-current-desktop-v57.qcow2

RYNIT_LAB_STATE=vm/state \
python3 vm/lab.py --timeout 180 test desktop \
  --image vm/state/artix-current-desktop-v57.qcow2

RYNIT_LAB_STATE=vm/state \
python3 vm/lab.py --timeout 180 test display-manager-greeter \
  --image vm/state/artix-current-desktop-v57.qcow2

RYNIT_LAB_STATE=vm/state \
python3 vm/lab.py test dinit \
  --image vm/state/artix-current-desktop-v57.qcow2

RYNIT_LAB_STATE=vm/state \
python3 vm/lab.py --timeout 180 test logging \
  --image vm/state/artix-current-desktop-v57.qcow2
```
