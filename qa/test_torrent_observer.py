import re
import tempfile
import threading
import time
import unittest
from pathlib import Path

from torrent_observer import PayloadWatch, SEEDING_ROW_TITLE_RE, SAVED_ROW_TITLE_RE, last_sample, multifile_cache


class PayloadObserverTests(unittest.TestCase):
    def test_payload_completion_clock_does_not_include_delayed_ui_consumer(self):
        with tempfile.TemporaryDirectory() as root:
            path = Path(root) / "payload.bin"
            path.write_bytes(b"\0" * 16384)
            with PayloadWatch(path, b"Z" * 16384) as watch:
                self.assertFalse(watch.done())
                path.write_bytes(b"Z" * 16384)
                self.assertTrue(watch.finished.wait(2))
                elapsed = watch.elapsed()
                threading.Event().wait(0.1)
                self.assertEqual(watch.elapsed(), elapsed)
                self.assertGreater(time.monotonic() - watch.started_at, elapsed)

    def test_partial_bytes_do_not_count_as_completed(self):
        with tempfile.TemporaryDirectory() as root:
            path = Path(root) / "payload.bin"
            path.write_bytes(b"Z" * 8192 + b"\0" * 8192)
            with PayloadWatch(path, b"Z" * 16384) as watch:
                self.assertFalse(watch.finished.wait(0.05))
            self.assertFalse(watch.thread.is_alive())

    def test_read_error_is_reported_instead_of_timing_success(self):
        with tempfile.TemporaryDirectory() as root:
            with PayloadWatch(Path(root) / "missing", b"Z") as watch:
                self.assertTrue(watch.finished.wait(2))
                with self.assertRaises(FileNotFoundError):
                    watch.done()

    def test_probe_sample_ignores_only_incomplete_trailing_line(self):
        with tempfile.TemporaryDirectory() as root:
            path = Path(root) / "samples.jsonl"
            path.write_text('{"progress_bytes": 16384}\n{"progress_bytes":', encoding="utf-8")
            self.assertEqual(last_sample(path), {"progress_bytes": 16384})
            path.write_text('{"progress_bytes":', encoding="utf-8")
            self.assertIsNone(last_sample(path))
            path.write_text('{broken}\n', encoding="utf-8")
            with self.assertRaises(ValueError):
                last_sample(path)

class MultifileCacheOracleTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.folder = Path(self.temp.name)
        self.lengths = {"fixture.bin": 262144, "nested/wanted.bin": 196613,
                        ".rdlm-piece-cache/1.bin": 98307}
        for relative, length in self.lengths.items():
            path = self.folder / relative
            path.parent.mkdir(parents=True, exist_ok=True)
            with path.open("wb") as file:
                file.truncate(length)
        self.checkpoint = {"version": 2, "selected": [0, 2], "receipt": {"files": [
            {"path": relative.replace("/", "\\"), "length": length}
            for relative, length in self.lengths.items()]}}

    def test_exact_v2_layout_accepts_windows_receipt_paths(self):
        self.assertEqual(multifile_cache(self.folder, self.checkpoint),
                         self.folder / ".rdlm-piece-cache/1.bin")

    def test_old_zero_length_cache_receipt_is_rejected(self):
        self.checkpoint["receipt"]["files"][-1]["length"] = 0
        with self.assertRaises(AssertionError):
            multifile_cache(self.folder, self.checkpoint)

    def test_missing_or_truncated_cache_is_rejected(self):
        path = self.folder / ".rdlm-piece-cache/1.bin"
        path.write_bytes(b"")
        with self.assertRaises(AssertionError):
            multifile_cache(self.folder, self.checkpoint)
        path.unlink()
        with self.assertRaises(AssertionError):
            multifile_cache(self.folder, self.checkpoint)

    def test_skipped_output_even_empty_is_rejected(self):
        (self.folder / "nested/skip.bin").touch()
        with self.assertRaises(AssertionError):
            multifile_cache(self.folder, self.checkpoint)

    def test_legacy_checkpoint_or_wrong_selection_is_rejected(self):
        self.checkpoint["version"] = 1
        with self.assertRaises(AssertionError):
            multifile_cache(self.folder, self.checkpoint)
        self.checkpoint["version"] = 2
        for selected in ([0, 0], [0, 1], [0, 3]):
            self.checkpoint["selected"] = selected
            with self.subTest(selected=selected), self.assertRaises(AssertionError):
                multifile_cache(self.folder, self.checkpoint)

    def test_duplicate_receipt_entry_is_rejected(self):
        self.checkpoint["receipt"]["files"].append(self.checkpoint["receipt"]["files"][0])
        with self.assertRaises(AssertionError):
            multifile_cache(self.folder, self.checkpoint)


class TorrentStatusSelectorTests(unittest.TestCase):
    row = "Seeding | 256.0 KiB / 256.0 KiB (100.0%)"
    hint = "Seeding opt-in berjalan sampai Pause. Mengaktifkannya tidak membuka koneksi."

    def test_saved_selector_matches_panel_row_not_home_list_status(self):
        panel = "Progres belum diverifikasi ulang. Mulai / lanjutkan untuk memeriksa data; persetujuan koneksi diperlukan."
        titles = ["Tersimpan, belum terhubung", panel]
        self.assertEqual([title for title in titles if re.match(SAVED_ROW_TITLE_RE, title)], [panel])

    def test_saved_home_status_alone_cannot_satisfy_panel_wait(self):
        titles = ["Tersimpan, belum terhubung", "Status: Tersimpan, belum terhubung | 0 B"]
        self.assertFalse(any(re.match(SAVED_ROW_TITLE_RE, title) for title in titles))

    def test_seeding_selector_matches_only_transfer_row_from_failure_uia(self):
        titles = [self.row, self.hint]
        matched = [title for title in titles if re.match(SEEDING_ROW_TITLE_RE, title)]
        self.assertEqual(matched, [self.row])

    def test_seeding_hint_without_active_row_cannot_satisfy_status_wait(self):
        titles = ["Paused | 256.0 KiB / 256.0 KiB", self.hint, "Status: " + self.row]
        matched = [title for title in titles if re.match(SEEDING_ROW_TITLE_RE, title)]
        self.assertEqual(matched, [])


if __name__ == "__main__":
    unittest.main()
