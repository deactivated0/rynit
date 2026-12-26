# Precompiled system unit graph

Rynit can load parsed unit definitions and a validated dependency graph from
`/etc/rynit/graph.cache`. The source unit files remain authoritative. Text
loading is the default. Select the cache with `rynit.graph=compiled` on the
Rynit guest's kernel command line. `rynit.graph=text` selects text loading
explicitly.

## Compile and update

Inside the Artix guest, run `rynalyze compile` as root. The command uses
`/usr/lib/rynit/system` and `/etc/rynit/system` with the normal override rules.
Create `/etc/rynit` as a root-owned directory if it is absent. For a guest
configured with `rynit.fstab=native`, use `rynalyze compile --fstab /etc/fstab`.
The compilation mode must match the boot mode. The cache applies to the
system manager. User managers continue to load their user configuration.

Recompile after changing units or installing or upgrading a service package.
You can then run `rynctl daemon-reload` to apply the configuration to an
already-running manager. Its usual rules for preserving running services
still apply. The default target, masks and enabled units remain runtime
settings. Changes to those settings take effect without recompiling the unit
definitions. When enabled units add edges to the selected boot target, Rynit
constructs and validates the resulting graph before activating it.

## Validation and recovery

The compiler checks all selected input files before and after compilation.
It writes and synchronizes a private staging file, renames it into place and
synchronizes the directory. Validation and staging failures leave the
previous cache in place. PID 1 opens the cache as a single file and falls back to the
ordinary loader if the cache is missing, inaccessible, stale or corrupt.
The same freshness checks apply at boot and reload. The manager reports
successful use as `RYNIT_GRAPH_SOURCE compiled` and logs the reason for a
fallback. The fallback is subject to the usual unit validation.

The cache records the selected file paths, filesystem and inode numbers,
size, mode, owner, and modification and status-change timestamps. A new
override, a removed unit, a replaced file, a permission change or a change
to native `/etc/fstab` invalidates the corresponding graph. Shadowed files
have no effect until selected. Copying the unit tree to another filesystem
requires recompiling there. The cache is capped at 32 MiB. Source ownership
and permissions are checked on use, and the cache and its parent must be
owned by the system manager's user and protected from other writers. CRC-64
detects accidental damage. The format version protects compatibility, and
the loader checks graph indexes, edges and topological order before use.

Use `rynit.graph=text` on the Rynit guest entry to bypass the cache. The guest
Dinit recovery entry remains available. [Artix guest validation](../benchmarks/results/graph-r24/README.md)

Current-source 30-pair measurements show the tradeoff depends on graph size.
For an 11-unit console graph, compiled loading removed nine PID 1 reads but
did not improve readiness. For a 523-unit graph on a flattened Artix image,
compiled loading removed 1,027 reads and improved manager-to-ready time by
17.023 ms at the paired median (95% median-rank interval 13.471–19.899 ms
faster); PID 1 PSS was 66.5 KiB higher and login readiness did not establish
a difference. The same 523-unit workload on a linked image had a timing
interval that crossed zero. These are VM results from one host and workload.
For large graphs, compile the cache and select `rynit.graph=compiled` when
manager readiness matters and the measured memory increase is acceptable.
Keep text loading as the normal default. [11-unit data](../benchmarks/results/graph-cache-r53/README.md) · [523-unit linked data](../benchmarks/results/graph-cache-523-r53/README.md) · [523-unit flattened data](../benchmarks/results/graph-cache-523-r53-flat/README.md)
