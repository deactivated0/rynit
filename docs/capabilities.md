# Service capabilities

A system service can narrow its Linux capability bounding set in its
`[Service]` section. Use one space-separated list of `CAP_*` names.
An empty `CapabilityBoundingSet=` drops every capability from that set.
An omitted directive leaves the inherited bounding set in place. The manager
only removes capabilities from the inherited set.
[Linux capability sets](https://man7.org/linux/man-pages/man7/capabilities.7.html)

Without either capability directive, Rynit leaves the child's inherited
capability sets alone before applying any configured user and group changes.
Ambient capabilities inherited from the manager can therefore reach a service
when Linux's credential and exec rules preserve them. `NoNewPrivileges=yes`
blocks gaining new privilege through exec; it does not revoke capabilities the
child already has. Per-unit capability directives are currently available only
to the system manager. An explicit empty `AmbientCapabilities=` clears
inherited ambient and inheritable capabilities for that system service.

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
operation. In the child launch path, Rynit narrows the bounding set and clears
inherited ambient capabilities when a policy is configured, applies
supplementary groups and user/group IDs, installs the requested capability
sets, then applies `NoNewPrivileges` and the seccomp filter. Any failed step
aborts the exec. Running with UID 0 still carries access to root-owned state.
Capabilities constrain individual privileged operations. Filesystem, network and account isolation require separate controls.

The release with capability directives changes the unit fingerprint used by the learned scheduler. Collect fresh timing samples after upgrading. [Scheduling profiles](scheduling.md)

[Artix KVM enforcement and startup checks](../benchmarks/results/capabilities-r22/README.md)

The [Artix TCG ambient inheritance probe](../benchmarks/results/ambient-capability-inheritance-r1/README.md) verifies that an unconfigured service retains inherited `CAP_CHOWN` with `NoNewPrivileges=yes`, while an explicit empty `AmbientCapabilities=` clears the ambient set. It is functional evidence for the recorded guest fixture, not a performance result.
