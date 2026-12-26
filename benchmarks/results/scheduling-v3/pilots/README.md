# Scheduling experiment pilots

The first pilot included the normal serial getty. Two of six evaluation traces ended with truncated serial records even though QEMU reported guest poweroff. Those attempts and their errors remain in `initial-serial-fixture/`.

The revised fixture isolates its reporting from getty and drains pending serial output before asking the guest to power off. It completed all six evaluation boots under the intended pressure modes. The study statistics use the separately instrumented full run.
