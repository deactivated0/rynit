# PipeWire desktop playback on Artix KVM

The guest logged in through PAM, started the packaged labwc, PipeWire and WirePlumber profile, and played sequential 523 Hz and 877 Hz tones through the HDA ALSA sink. Artix ran in QEMU/KVM with Intel HDA emulation and a host WAV file backend. Both expected tones appeared in order in the captured PCM on four vCPUs with 4 GiB RAM and one vCPU with 1 GiB RAM. The guest account's audio group membership and the stimulus file were confined to disposable test boots. The ordinary desktop workload and a Dinit recovery boot also passed. Four-vCPU capture · Four-vCPU report · Single-vCPU report · Desktop regression check · Dinit recovery

QEMU wrote the PCM on the initial run but left the RIFF and data size fields at zero when stopped after guest logout. The verifier now calculates those sizes from the captured byte count while preserving the PCM. Tests verify that header completion leaves samples intact and that the signal check rejects silence and reversed tones. The initial failed verification and an unfinished capture remain available. Initial trace · Unfinished capture

This checks playback across the virtual HDA device. The timestamps describe positions in the capture file. Physical audio latency, fidelity, and hardware behavior remain unverified.

```sh
vm/lab.py --timeout 90 deploy --refresh-fixtures --linked \
  --base vm/state/artix.polkit-r8.qcow2 --output vm/state/artix.desktop-audio.qcow2
vm/lab.py --timeout 90 test desktop-audio --image vm/state/artix.desktop-audio.qcow2
vm/lab.py --cpus 1 --memory 1024 --timeout 90 test desktop-audio --image vm/state/artix.desktop-audio.qcow2
vm/lab.py --timeout 90 test desktop --image vm/state/artix.desktop-audio.qcow2
vm/lab.py --timeout 90 test dinit --image vm/state/artix.desktop-audio.qcow2
```
