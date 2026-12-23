"""Exercise runner guards and cleanup without importing its desktop entry point."""
import ast
import ctypes
from pathlib import Path
import subprocess
from types import SimpleNamespace
import unittest
from unittest.mock import Mock


TREE = ast.parse(Path(__file__).with_name("desktop-row-actions.py").read_text(encoding="utf-8"))


def load_functions(scope, *names):
    nodes = [next(node for node in ast.walk(TREE)
                  if isinstance(node, ast.FunctionDef) and node.name == name) for name in names]
    exec(compile(ast.Module(body=nodes, type_ignores=[]), "<row-runner-functions>", "exec"), scope)
    return scope


def bounds(left=0, top=0, right=100, bottom=100):
    return SimpleNamespace(left=left, top=top, right=right, bottom=bottom)


class RowGuardTests(unittest.TestCase):
    def setUp(self):
        self.user32 = Mock()
        self.user32.GetForegroundWindow.return_value = 101
        self.native = Mock(handle=101)
        self.native.rectangle.return_value = bounds()
        self.scope = load_functions({
            "ctypes": SimpleNamespace(windll=SimpleNamespace(user32=self.user32),
                                      c_ulong=ctypes.c_ulong, byref=ctypes.byref),
            "native": self.native, "process": Mock(pid=10), "report": {}, "theme": "dark",
        }, "owned", "contained", "click", "qa_clipboard_written", "qa_explorer")

        def wait_until(timeout, interval, condition):
            for _ in range(10):
                if condition():
                    return
            raise TimeoutError("Mock target did not settle")

        self.scope["wait_until"] = wait_until
        self.target = Mock()
        self.target.rectangle.return_value = bounds(10, 10, 90, 90)
        self.target.window_text.return_value = "QA row"

    def test_containment_rejects_all_edges_and_empty_targets(self):
        cases = [((1, 1, 99, 99), True), ((0, 0, 100, 100), True),
                 ((-1, 1, 99, 99), False), ((1, -1, 99, 99), False),
                 ((1, 1, 101, 99), False), ((1, 1, 99, 101), False),
                 ((1, 1, 1, 99), False), ((1, 1, 99, 1), False)]
        for rect, expected in cases:
            with self.subTest(rect=rect):
                self.assertEqual(self.scope["contained"](bounds(*rect)), expected)

    def test_foreign_foreground_stops_before_any_mouse_input(self):
        self.user32.GetForegroundWindow.return_value = 202
        with self.assertRaisesRegex(AssertionError, "Foreign foreground"):
            self.scope["click"](self.target)
        self.target.move_mouse_input.assert_not_called()
        self.target.click_input.assert_not_called()
        self.assertEqual(self.scope["report"]["foreign_foreground"]["hwnd"], 202)

    def test_outside_target_stops_before_mouse_move(self):
        self.target.rectangle.return_value = bounds(10, 110, 90, 130)
        with self.assertRaisesRegex(AssertionError, "outside the QA window"):
            self.scope["click"](self.target)
        self.target.move_mouse_input.assert_not_called()

    def test_target_leaving_window_during_hover_stops_click(self):
        self.target.move_mouse_input.side_effect = lambda **kwargs: setattr(
            self.target.rectangle, "return_value", bounds(10, 110, 90, 130))
        with self.assertRaisesRegex(AssertionError, "outside the QA window"):
            self.scope["click"](self.target)
        self.target.click_input.assert_not_called()

    def test_stable_single_and_double_click_use_guarded_target(self):
        self.scope["click"](self.target, button="right")
        self.target.move_mouse_input.assert_called_once_with(coords=(50, 50), absolute=True)
        self.target.click_input.assert_called_once_with(button="right")
        self.target.double_click_input.assert_not_called()
        self.scope["click"](self.target, double=True)
        self.target.double_click_input.assert_called_once_with()
        self.assertEqual(len(self.scope["report"]["click_targets"]), 2)

    def test_foreign_clipboard_owner_is_rejected(self):
        self.user32.GetClipboardSequenceNumber.return_value = 2
        self.user32.GetClipboardOwner.return_value = 202

        def foreign_pid(hwnd, pid):
            pid._obj.value = 999

        self.user32.GetWindowThreadProcessId.side_effect = foreign_pid
        self.assertFalse(self.scope["qa_clipboard_written"](1))

    def test_unchanged_clipboard_sequence_is_rejected(self):
        self.user32.GetClipboardSequenceNumber.return_value = 1
        self.assertFalse(self.scope["qa_clipboard_written"](1))
        self.user32.GetClipboardOwner.assert_not_called()

    def test_arboard_ownerless_clipboard_requires_changed_sequence(self):
        self.user32.GetClipboardSequenceNumber.return_value = 2
        self.user32.GetClipboardOwner.return_value = 0
        self.assertTrue(self.scope["qa_clipboard_written"](1))

    def test_explorer_checks_all_tabs_sharing_foreground_hwnd(self):
        folder = Path("qa-fixtures")
        self.scope.update(Path=Path, unquote=lambda value: value,
                          urlsplit=lambda value: SimpleNamespace(scheme="file", path=value),
                          folder=folder, shell=Mock())
        self.scope["shell"].Windows.return_value = [
            SimpleNamespace(HWND=101, FullName="explorer.exe", LocationURL="wrong-folder"),
            SimpleNamespace(HWND=101, FullName="explorer.exe", LocationURL=str(folder)),
        ]
        self.assertTrue(self.scope["qa_explorer"]())
        self.user32.GetForegroundWindow.return_value = 202
        self.assertFalse(self.scope["qa_explorer"]())


class RowCleanupTests(unittest.TestCase):
    def setUp(self):
        # Compile only the real inner finally block; all process calls are mocks.
        cleanup = next(node.finalbody for node in ast.walk(TREE)
                       if isinstance(node, ast.Try) and any(
                           isinstance(child, ast.Call) and isinstance(child.func, ast.Attribute)
                           and isinstance(child.func.value, ast.Name)
                           and child.func.value.id == "subprocess" and child.func.attr == "run"
                           for stmt in node.finalbody for child in ast.walk(stmt)))
        node = ast.parse("def cleanup():\n    pass\n").body[0]
        node.body = cleanup
        module = ast.fix_missing_locations(ast.Module(body=[node], type_ignores=[]))
        self.command = Mock(return_value=SimpleNamespace(returncode=0))
        self.process = Mock()
        self.report = {"checks": ["prior result"], "status": "running"}
        self.env = {"RDLM_CONFIG_DIR": "isolated-qa-config"}
        scope = {"subprocess": SimpleNamespace(run=self.command, TimeoutExpired=subprocess.TimeoutExpired),
                 "process": self.process, "env": self.env, "BIN": Path("qa-bin"),
                 "theme": "dark", "report": self.report}
        exec(compile(module, "<row-runner-cleanup>", "exec"), scope)
        self.cleanup = scope["cleanup"]

    def test_exit_uses_only_qa_environment_and_waits_for_owned_process(self):
        self.cleanup()
        self.command.assert_called_once_with([str(Path("qa-bin/rdlm.exe")), "exit"],
                                             env=self.env, capture_output=True, timeout=15)
        self.process.wait.assert_called_once_with(timeout=15)
        self.process.terminate.assert_not_called()
        self.assertTrue(self.report["cleanup"][0]["isolated_app_stopped"])

    def test_exit_timeout_still_waits_for_owned_process(self):
        self.command.side_effect = subprocess.TimeoutExpired("qa exit", 15)
        self.cleanup()
        self.process.wait.assert_called_once_with(timeout=15)
        self.assertEqual(self.report["cleanup_errors"][0]["step"], "exit")

    def test_nonzero_exit_is_recorded_not_silently_passed(self):
        self.command.return_value.returncode = 1
        self.cleanup()
        self.assertEqual(self.report["cleanup_errors"][0]["step"], "exit")
        self.process.wait.assert_called_once_with(timeout=15)

    def test_wait_timeout_terminates_only_owned_process(self):
        self.process.wait.side_effect = [subprocess.TimeoutExpired("qa process", 15), 0]
        self.cleanup()
        self.process.terminate.assert_called_once_with()
        self.assertEqual(self.process.wait.call_count, 2)
        self.assertTrue(self.report["cleanup"][0]["forced_termination"])
        self.assertTrue(self.report["cleanup"][0]["isolated_app_stopped"])
        self.assertEqual(self.report["cleanup_errors"][0]["step"], "wait")

    def test_cleanup_failure_does_not_replace_original_guard_error(self):
        self.command.side_effect = PermissionError("QA exit denied")
        try:
            try:
                raise AssertionError("Foreign foreground")
            finally:
                self.cleanup()
        except BaseException as error:
            self.assertIsInstance(error, AssertionError)
            self.assertEqual(str(error), "Foreign foreground")
        self.process.wait.assert_called_once_with(timeout=15)
        self.assertEqual(self.report["checks"], ["prior result"])

    def test_terminate_failure_is_recorded_without_claiming_shutdown(self):
        self.process.wait.side_effect = subprocess.TimeoutExpired("qa process", 15)
        self.process.terminate.side_effect = PermissionError("QA process denied")
        self.cleanup()
        self.assertFalse(self.report["cleanup"][0]["isolated_app_stopped"])
        self.assertEqual([entry["step"] for entry in self.report["cleanup_errors"]],
                         ["wait", "terminate"])

    def test_unexpected_wait_failure_is_recorded(self):
        self.process.wait.side_effect = PermissionError("QA wait denied")
        self.cleanup()
        self.assertFalse(self.report["cleanup"][0]["isolated_app_stopped"])
        self.assertEqual(self.report["cleanup_errors"][0]["step"], "wait")
        self.process.terminate.assert_not_called()

    def test_cleanup_errors_cannot_finish_with_passed_status(self):
        outer = next(node for node in TREE.body if isinstance(node, ast.Try))
        gate = next(node for node in outer.body if isinstance(node, ast.If)
                    and ast.unparse(node.test) == "report.get('cleanup_errors')")
        self.report["cleanup_errors"] = [{"step": "exit", "error": "denied"}]
        with self.assertRaisesRegex(RuntimeError, "QA cleanup failed"):
            exec(compile(ast.Module(body=[gate], type_ignores=[]), "<row-cleanup-status>", "exec"),
                 {"report": self.report})
        self.assertNotEqual(self.report["status"], "passed")


if __name__ == "__main__":
    unittest.main()
