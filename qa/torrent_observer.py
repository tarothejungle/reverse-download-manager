"""Read-only status selectors and payload timing; no foreground input."""
import json
import threading
import time

SEEDING_ROW_TITLE_RE = r"^Seeding \| "
SAVED_ROW_TITLE_RE = r"^Progres belum diverifikasi ulang\."


def multifile_cache(folder, checkpoint):
    assert checkpoint["version"] == 2, "Native fixture must use checkpoint v2"
    selected = checkpoint["selected"]
    assert len(selected) == 2 and len(set(selected)) == 2
    skipped = {0, 1, 2} - set(selected)
    assert len(skipped) == 1 and set(selected) <= {0, 1, 2}
    cache_path = f".rdlm-piece-cache/{skipped.pop()}.bin"
    expected = {"fixture.bin": 262144, "nested/wanted.bin": 196613, cache_path: 98307}
    entries = checkpoint["receipt"]["files"]
    actual = {entry["path"].replace("\\", "/"): entry["length"] for entry in entries}
    assert len(entries) == len(expected) and actual == expected, (actual, expected)
    assert not (folder / "nested/skip.bin").exists(), "Deselected file leaked into output"
    for relative, length in expected.items():
        assert (folder / relative).is_file() and (folder / relative).stat().st_size == length, relative
    return folder / cache_path


class PayloadWatch:
    def __init__(self, path, expected):
        self.path = path
        self.expected = expected
        self.started_at = None
        self.completed_at = None
        self.error = None
        self.finished = threading.Event()
        self.stop = threading.Event()
        self.thread = threading.Thread(target=self._observe, daemon=True)

    def __enter__(self):
        self.started_at = time.monotonic()
        self.thread.start()
        return self

    def _observe(self):
        try:
            while not self.stop.is_set():
                if self.path.read_bytes() == self.expected:
                    self.completed_at = time.monotonic()
                    self.finished.set()
                    return
                self.stop.wait(0.01)
        except Exception as error:
            self.error = error
            self.finished.set()

    def done(self):
        if self.error:
            raise self.error
        return self.finished.is_set()

    def elapsed(self):
        if not self.done():
            raise AssertionError("Payload has not completed")
        return self.completed_at - self.started_at

    def __exit__(self, *_):
        self.stop.set()
        self.thread.join(timeout=5)
        if self.thread.is_alive():
            raise AssertionError("Payload observer did not stop")


def last_sample(path):
    if not path.exists():
        return None
    data = path.read_text(encoding="utf-8")
    lines = data.split("\n")
    # A writer may still be appending the last line; only newline-ended samples count.
    if len(lines) < 2:
        return None
    return json.loads(lines[-2])
