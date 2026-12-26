import tempfile
import unittest
import wave
from pathlib import Path

from audio_probe import create_stimulus, save_qemu_capture, verify_capture


class AudioProbeTests(unittest.TestCase):
    def test_finalizes_only_the_unfinished_header_without_changing_samples(self):
        with tempfile.TemporaryDirectory() as directory:
            source = Path(directory) / "unfinished.wav"
            output = Path(directory) / "verified.wav"
            create_stimulus(source)
            original = source.read_bytes()
            unfinished = original[:4] + bytes(4) + original[8:40] + bytes(4) + original[44:]
            source.write_bytes(unfinished)
            self.assertTrue(save_qemu_capture(source, output))
            self.assertEqual(output.read_bytes(), original)
            source.write_bytes(unfinished[:-1])
            with self.assertRaisesRegex(ValueError, "incomplete stereo"):
                save_qemu_capture(source, output)

    def test_rejects_silence_and_reversed_tones(self):
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "capture.wav"
            create_stimulus(path)
            self.assertEqual([tone["frequency_hz"] for tone in verify_capture(path)["tones"]], [523, 877])
            with wave.open(str(path), "rb") as wav:
                metadata = wav.getparams()
                first = wav.readframes(24_000)
                second = wav.readframes(24_000)
            for payload in (bytes(len(first) + len(second)), second + first):
                with wave.open(str(path), "wb") as wav:
                    wav.setparams(metadata)
                    wav.writeframes(payload)
                with self.assertRaisesRegex(ValueError, "expected tones in order"):
                    verify_capture(path)


if __name__ == "__main__":
    unittest.main()
