# Service capabilities

A system service can narrow its Linux capability bounding set in its
`[Service]` section. Use one space-separated list of `CAP_*` names.
An empty `CapabilityBoundingSet=` drops every capability from that set.
An omitted directive leaves the inherited bounding set in place. The manager
only removes capabilities from the inherited set.
[Linux capability sets](https://man7.org/linux/man-pages/man7/capabilities.7.html)

This example runs a service as UID and GID 1200 and explicitly grants the
capability to bind privileged network ports:

```ini
[Service]
Type=exec
ExecStart=/usr/bin/example-server
User=1200
Group=1200
CapabilityBoundingSet=CAP_NET_BIND_SERVICE
AmbientCapabilities=CAP_NET_BIND_SERVICE
```

Explicit ambient grants must appear in `CapabilityBoundingSet` and be available in the manager’s inherited bounding and permitted sets. Rynit clears
inherited ambient capabilities for services with a capability policy and
replaces the inheritable set with the explicitly requested ambient list.
For a UID change to a non-root account, Rynit retains permitted capabilities
only through that transition and replaces the permitted and effective sets
with the ambient grants before exec. An empty `AmbientCapabilities=` clears
ambient and inheritable capabilities. Setting a bounding mask on a non-root
service makes capabilities eligible subject to kernel rules. Use an ambient
grant when the executable needs the capability at startup.
[Ambient capability requirements](https://man7.org/linux/man-pages/man2/PR_CAP_AMBIENT_RAISE.2const.html)

`NoNewPrivileges=yes` remains the default. Configured capability policies
require the system manager and fail service launch if the kernel rejects an
operation. Running with UID 0 still carries access to root-owned state.
Capabilities constrain individual privileged operations. Filesystem, network and account isolation require separate controls.

The release with capability directives changes the unit fingerprint used by the learned scheduler. Collect fresh timing samples after upgrading. [Scheduling profiles](scheduling.md)

[Artix KVM enforcement and startup checks](../benchmarks/results/capabilities-r22/README.md)
