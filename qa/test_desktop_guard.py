import unittest
from unittest.mock import patch
from pathlib import Path

from desktop_guard import DesktopGuard, descends_from


class ForegroundOwnershipTests(unittest.TestCase):
    def test_only_owned_browser_and_descendants_match(self):
        parents = {101: 10, 102: 101, 103: 102, 201: 10, 202: 201}
        for pid in [101, 102, 103]:
            self.assertTrue(descends_from(pid, parents, {101}))
        for pid in [0, 10, 201, 202, 999]:
            self.assertFalse(descends_from(pid, parents, {101}))

    def test_missing_parents_and_cycles_fail_closed(self):
        self.assertFalse(descends_from(103, {103: 102}, {101}))
        self.assertFalse(descends_from(102, {102: 103, 103: 102}, {101}))

    def test_detached_app_requires_the_exact_copied_binary_directory(self):
        guard = DesktopGuard(101, "qa/bin")
        with patch.object(guard, "parents", return_value={201: 10}):
            with patch.object(guard, "image_path", return_value=Path("qa/bin/rdlm-gui.exe").resolve()):
                self.assertTrue(guard.owns(201))
            with patch.object(guard, "image_path", return_value=Path("production/rdlm-gui.exe").resolve()):
                self.assertFalse(guard.owns(201))
            with patch.object(guard, "image_path", return_value=None):
                self.assertFalse(guard.owns(201))


if __name__ == "__main__":
    unittest.main()
