"""Small, private cache for hashes of unchanged benchmark artifacts."""

import hashlib
import json
import os
from pathlib import Path
import re
import stat
import tempfile


class Sha256Cache:
    """Reuse hashes only while file identity and change times match."""

    VERSION = 1

    def __init__(self, path):
        self.path = Path(path).expanduser()
        self.entries = {}
        self.hits = 0
        self.misses = 0
        self._prepare_directory()
        self._load()

    @classmethod
    def default_path(cls):
        override = os.environ.get("RYNIT_BENCH_HASH_CACHE")
        state = Path(__file__).resolve().parents[1] / "vm" / "state"
        path = (Path(override).expanduser() if override
                else state / "benchmark-cache" / "sha256.json")
        root = Path(__file__).resolve().parents[1]
        resolved_state = state.resolve(strict=True)
        resolved_parent = path.resolve().parent
        probe = resolved_parent
        while not probe.exists():
            if probe.parent == probe:
                raise ValueError("cannot locate VM hash cache storage on Games2")
            probe = probe.parent
        if (resolved_state.stat().st_dev != root.stat().st_dev
                or probe.stat().st_dev != root.stat().st_dev):
            raise ValueError("benchmark hash cache must be stored under vm/state on Games2")
        if not resolved_parent.is_relative_to(resolved_state):
            raise ValueError("benchmark hash cache must be stored under vm/state on Games2")
        return path

    def _prepare_directory(self):
        self.path.parent.mkdir(mode=0o700, parents=True, exist_ok=True)
        info = self.path.parent.lstat()
        if not stat.S_ISDIR(info.st_mode) or info.st_uid != os.getuid() or info.st_mode & 0o077:
            raise PermissionError("benchmark hash cache directory must be private and owned by the current user")

    def _load(self):
        try:
            info = self.path.lstat()
            if (not stat.S_ISREG(info.st_mode) or info.st_uid != os.getuid()
                    or info.st_mode & 0o077 or info.st_size > 8 * 1024 * 1024):
                return
            document = json.loads(self.path.read_text())
            if document.get("version") != self.VERSION or not isinstance(document.get("files"), dict):
                return
            self.entries = {
                key: row for key, row in document["files"].items()
                if isinstance(key, str) and isinstance(row, dict)
                and isinstance(row.get("signature"), list) and len(row["signature"]) == 5
                and all(isinstance(value, int) and value >= 0 for value in row["signature"])
                and isinstance(row.get("sha256"), str)
                and re.fullmatch(r"[0-9a-f]{64}", row["sha256"])
            }
        except (OSError, ValueError, AttributeError, TypeError):
            # Missing or corrupt cache data costs hashing time only.
            self.entries = {}

    @staticmethod
    def _signature(info):
        return [info.st_dev, info.st_ino, info.st_size, info.st_mtime_ns, info.st_ctime_ns]

    def sha256(self, path):
        path = Path(path).resolve(strict=True)
        before = path.stat()
        if not stat.S_ISREG(before.st_mode):
            raise ValueError(f"not a regular benchmark artifact: {path}")
        signature = self._signature(before)
        key = str(path)
        cached = self.entries.get(key)
        if (isinstance(cached, dict) and cached.get("signature") == signature
                and isinstance(cached.get("sha256"), str)
                and re.fullmatch(r"[0-9a-f]{64}", cached["sha256"])):
            self.hits += 1
            return cached["sha256"]

        self.misses += 1
        flags = os.O_RDONLY | os.O_CLOEXEC | getattr(os, "O_NOFOLLOW", 0)
        descriptor = os.open(path, flags)
        try:
            opened = os.fstat(descriptor)
            if self._signature(opened) != signature or not stat.S_ISREG(opened.st_mode):
                raise RuntimeError(f"benchmark artifact changed before hashing: {path}")
            with os.fdopen(descriptor, "rb", closefd=False) as handle:
                digest = hashlib.file_digest(handle, "sha256").hexdigest()
            finished = os.fstat(descriptor)
        finally:
            os.close(descriptor)
        after = path.stat()
        if self._signature(finished) != signature or self._signature(after) != signature:
            raise RuntimeError(f"benchmark artifact changed while hashing: {path}")
        self.entries[key] = {"signature": signature, "sha256": digest}
        if len(self.entries) > 4096:
            self.entries.pop(next(iter(self.entries)))
        self.save()
        return digest

    def save(self):
        self._prepare_directory()
        document = {"version": self.VERSION, "files": self.entries}
        descriptor, temporary = tempfile.mkstemp(prefix=".sha256-", dir=self.path.parent)
        try:
            with os.fdopen(descriptor, "w") as handle:
                os.fchmod(handle.fileno(), 0o600)
                json.dump(document, handle, sort_keys=True, separators=(",", ":"))
                handle.write("\n")
                handle.flush()
                os.fsync(handle.fileno())
            os.replace(temporary, self.path)
            directory_fd = os.open(self.path.parent, os.O_RDONLY | os.O_DIRECTORY | os.O_CLOEXEC)
            try:
                os.fsync(directory_fd)
            finally:
                os.close(directory_fd)
        except BaseException:
            try:
                os.unlink(temporary)
            except FileNotFoundError:
                pass
            raise

    def report(self):
        return {
            "mode": "metadata-validated SHA-256 cache",
            "path": str(self.path.resolve()),
            "hits": self.hits,
            "misses": self.misses,
        }
