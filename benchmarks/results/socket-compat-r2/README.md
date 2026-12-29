# Socket activation compatibility in Artix KVM

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

The Artix-built `rynit-compat` 0.1.0-2 package passed end-to-end activation
through libelogind 257.16-1 and its `sd_listen_fds_with_names` ABI. The guest
queued a Unix connection from an unprivileged client, then checked the names
returned on Unix, TCP and UDP traffic. PID 1 tracked the directly executed
fixture as UID 65534, and the fixture reported native readiness. The checks
also verified stale activation environment replacement, close-on-exec flags,
reactivation after SIGKILL and failure reset, and listener restart. The guest
shut down with root read-only and zero managed mounts remaining.
Guest provisioning · Guest test · Guest report

The separate descriptor test forced a two-way FD collision and relocation of
the native notification socket. It verified preservation of socket identity,
close-on-exec of the old high descriptor, and rejection of an occupied slot,
a non-listening stream and a notifier alias. The native socket activation,
packaged smoke and Dinit recovery guest tests passed. All privileged actions
took place in the guest.
Native socket test · Smoke · Dinit recovery

The adapter executable was 402,400 bytes stripped. Its package installs the
adapter and `systemctl` shim under `/usr/lib/rynit/compat/`. The core r28
package extracted from this build and from the prior LUKS validation image
contained byte-identical `/usr/bin/rynit` executables.
Package build · Package export · Hashes and guest configuration

## Warm service readiness

One guest with four host-passthrough vCPUs and 4 GiB of RAM ran one warm-up
pair followed by 30 measured pairs. Each service started as UID 65534 with
three already-open listeners, executed the same fixture binary, and reported
native readiness. The measurement spans the blocking start request and its
reply. Order alternated between pairs. Each stop and serial write occurred
outside the timed interval. The compatibility path adds an executable image
and a call into libelogind. The measured interval includes all of those
costs plus guest scheduling and control IPC. Host cache and background load
were uncontrolled. The result measures warm process startup in this guest.
All samples and full statistics

| Path | Median | Mean | Min | Max | Std. dev. | P95 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Native | 0.556 ms | 0.568 ms | 0.483 ms | 0.776 ms | 0.070 ms | 0.696 ms |
| Adapter | 1.071 ms | 1.162 ms | 0.956 ms | 1.959 ms | 0.244 ms | 1.815 ms |
| Paired added time | 0.518 ms | 0.594 ms | 0.394 ms | 1.285 ms | 0.213 ms | 1.040 ms |

The 95% median rank interval for paired added time was 0.476–0.549 ms. With
30 pairs the report includes P95.

```sh
cargo build --locked -p rynit-compat --bin rynit-sd-listen
python3 vm/test-sd-listen.py target/debug/rynit-sd-listen
vm/lab.py --timeout 90 deploy --build-in-guest --with-extras compat --linked \
  --base vm/state/artix.luks-r28.qcow2 --output vm/state/artix.sdlisten-compat-r2.qcow2
vm/lab.py --timeout 90 deploy --refresh-fixtures --linked \
  --base vm/state/artix.sdlisten-compat-r2.qcow2 --output vm/state/artix.sdlisten-compat-validation-r2.qcow2
vm/lab.py --timeout 90 test sdlisten --image vm/state/artix.sdlisten-compat-validation-r2.qcow2
python3 benchmarks/socket_latency.py vm/state/artix.sdlisten-compat-validation-r2-sdlisten-test.serial
```
