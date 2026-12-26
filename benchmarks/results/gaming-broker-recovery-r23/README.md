# Gaming broker recovery in Artix KVM

The CPU-only run killed broker 238 while workload 240 slept. Broker 255 started automatically. The workload stayed in the original cgroup until the fixture terminated it. The guest verified exit status 143, removal of the delegated subtree and absence of a broker process without another launch. The separate one-second sleeping-workload sample recorded zero broker runtime. The guest completed the lifecycle suite and shut down without force. Dinit recovery reached login.

The first attempt triggered the shell error handler on expected termination. The corrected fixture checks the wait status explicitly. One successful recovery does not cover simultaneous crashes or a failed cgroup filesystem. Reproduce with the Artix lab deployment flags --build-in-guest --with-extras gaming --vm-reexec-test --linked and test gaming with a 210 second timeout. No GPU was used.
