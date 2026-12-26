# Nonblocking gaming broker first Artix validation (r144)

The broker accepts clients with nonblocking sockets, buffers bounded requests, and expires incomplete requests through an epoll wait limited to the nearest 500 ms client deadline. This prevents a stalled launch client from serializing later game requests.

The rynit-gaming 0.1.0-20 package was built inside Artix with the VM lab's in-guest package build, then installed and tested on a disposable linked QCOW2 image. The guest used Artix kernel 7.3.8-artix1-1, four host-passthrough vCPUs, 4 GiB RAM, and VirtIO storage/network.

The integration test held a partial broker request open from an unprivileged game process while a second valid game launched. The second launch completed in 17 ms in this single VM observation. The gaming lifecycle completed with orderly shutdown, root read-only and zero managed mounts. The same image reached Dinit recovery readiness. Both QEMU runs returned status 0. The raw serial traces, JSON reports, package, image-chain information, input hashes and package checksum are stored in this directory.

This tests request concurrency and lifecycle, not a statistical launch-latency distribution, kernel wakeup tracepoints, frame times, or physical GPU performance. The follow-up r145 evidence includes bounded stack scratch in expiration cleanup and a 15 ms run of the same scenario: [r145 report](../gaming-broker-nonblocking-r145/README.md).
