# Persistent archive recovery in Artix KVM

The first boot recovered from a torn tail, read-only storage, exhausted log storage and guest root exhaustion. The second boot checked previous-boot history. Both powered off without force with root read-only and no managed mounts. Dinit recovery reached login. See the guest package build for short-read and hard-link regression tests.

Reproduce with a linked guest build using the VM re-exec test feature, then run the logging and dinit suites against that image. Each suite ran once. The short-read test simulates metadata reporting one more byte than the file contains. Physical media failure and power loss were not tested.
