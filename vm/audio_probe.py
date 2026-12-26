"""Generate a two-tone stimulus and verify the QEMU audio backend's capture."""

from array import array
import math
import struct
import sys
import wave

FREQUENCIES = (523, 877)
RATE = 48_000


def save_qemu_capture(source, destination):
    # QEMU can leave both size fields zero if its WAV output stream remains
    # open when the harness stops the emulator after the serial logout.
    with source.open("rb") as stream:
        data = bytearray(stream.read(16 * 1024 * 1024 + 1))
    if len(data) > 16 * 1024 * 1024:
        raise ValueError("QEMU WAV capture exceeds the test size limit")
    unfinished = (data[:20] == b"RIFF\0\0\0\0WAVEfmt \x10\0\0\0"
                  and data[36:44] == b"data\0\0\0\0")
    if unfinished:
        if len(data) <= 44 or (len(data) - 44) % 4 != 0:
            raise ValueError("incomplete stereo PCM frames in QEMU capture")
        struct.pack_into("<I", data, 4, len(data) - 8)
        struct.pack_into("<I", data, 40, len(data) - 44)
    destination.write_bytes(data)
    return unfinished


def create_stimulus(path):
    samples = array("h")
    for frequency in FREQUENCIES:
        for frame in range(RATE // 2):
            sample = int(12_000 * math.sin(math.tau * frequency * frame / RATE))
            samples.extend((sample, sample))
    if sys.byteorder != "little":
        samples.byteswap()
    with wave.open(str(path), "wb") as wav:
        wav.setparams((2, 2, RATE, 0, "NONE", "not compressed"))
        wav.writeframes(samples.tobytes())


def verify_capture(path):
    with wave.open(str(path), "rb") as wav:
        rate = wav.getframerate()
        channels = wav.getnchannels()
        if wav.getsampwidth() != 2 or not 8_000 <= rate <= 192_000 or channels not in (1, 2):
            raise ValueError("unexpected QEMU WAV format")
        block = rate // 10
        kernels = [
            [(math.cos(math.tau * f * n / rate), math.sin(math.tau * f * n / rate))
             for n in range(block)]
            for f in FREQUENCIES
        ]
        verified = []
        consecutive = 0
        for index in range(min(200, wav.getnframes() // block)):
            raw = wav.readframes(block)
            if len(raw) != block * channels * 2:
                break
            samples = array("h", raw)
            if sys.byteorder != "little":
                samples.byteswap()
            samples = samples[::channels]
            energy = sum(sample * sample for sample in samples)
            position = len(verified)
            real = sum(sample * pair[0] for sample, pair in zip(samples, kernels[position]))
            imag = sum(sample * pair[1] for sample, pair in zip(samples, kernels[position]))
            # Require both audible amplitude and energy concentrated near the
            # expected frequency. Ignore silence and the transition block.
            match = energy > block * 100**2 and 2 * (real**2 + imag**2) > 0.75 * block * energy
            consecutive = consecutive + 1 if match else 0
            if consecutive == 2:
                verified.append({"frequency_hz": FREQUENCIES[position], "start_ms": (index - 1) * 100})
                consecutive = 0
                if len(verified) == len(FREQUENCIES):
                    return {"sample_rate_hz": rate, "channels": channels, "tones": verified}
    raise ValueError("capture did not contain both expected tones in order")
