"""Exercise both rollback paths and ordinary re-exec on a test package image."""
import argparse
import json
from pathlib import Path
import subprocess
import sys
import lab


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("image", type=Path)
    parser.add_argument("results", type=Path)
    args = parser.parse_args()
    image = args.image.resolve(strict=True)
    if not lab.is_state_child(image):
        parser.error("expected a lab image")
    args.results.mkdir(parents=True, exist_ok=False)
    failures = []
    for kind in ("reexec-rollback", "reexec-rollback-late", "reexec-config-race", "reexec-failure", "reexec", "smoke", "dinit"):
        print(kind, flush=True)
        serial = lab.STATE / f"{image.stem}-{'reexec' if kind.startswith('reexec') else kind}-test.serial"
        previous = serial.stat().st_mtime_ns if serial.exists() else None
        result = subprocess.run([sys.executable, lab.__file__, "--timeout", "90", "test",
                                 kind, "--image", str(image)], capture_output=True)
        prefix = args.results / kind
        prefix.with_suffix(".stdout").write_bytes(result.stdout)
        prefix.with_suffix(".stderr").write_bytes(result.stderr)
        if not serial.exists() or serial.stat().st_mtime_ns == previous:
            failures.append(kind)
            continue
        raw = serial.read_bytes()
        prefix.with_suffix(".serial").write_bytes(raw)
        if result.returncode or (kind == "reexec-rollback" and
                raw.count(b"VM-injected manager restore failure after descriptor adoption") != 1):
            failures.append(kind)
            continue
        report = json.loads(result.stdout)
        prefix.with_suffix(".json").write_text(json.dumps(report, indent=2) + "\n")
    if failures:
        sys.exit(f"failed suites: {', '.join(failures)}")


if __name__ == "__main__":
    main()
