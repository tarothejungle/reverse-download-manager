import importlib.util
import io
import json
from pathlib import Path
import tempfile
import unittest
from contextlib import redirect_stdout
from unittest.mock import Mock, patch


spec = importlib.util.spec_from_file_location("headed_qa", Path(__file__).with_name("browser-headed-e2e.py"))
headed = importlib.util.module_from_spec(spec)
spec.loader.exec_module(headed)


class HeadedCleanupTests(unittest.TestCase):
    def test_chrome_permission_denial_matches_real_deny_label(self):
        self.assertIn("Deny", headed.permission_button_names(False))
        self.assertNotIn("Allow", headed.permission_button_names(False))
        self.assertNotIn("Deny", headed.permission_button_names(True))

    def test_app_exit_precedes_browser_and_driver_shutdown(self):
        port = self.config / "app.port"
        port.write_text("12345", encoding="utf-8")
        order = []

        def exit_app(*args, **kwargs):
            order.append("app")
            port.unlink()
            return Mock(returncode=0)

        self.command.side_effect = exit_app
        self.context.close.side_effect = lambda: order.append("browser")
        self.driver.stop.side_effect = lambda: order.append("driver")
        self.cleanup()
        self.assertEqual(order, ["app", "browser", "driver"])

    def setUp(self):
        self.temp = tempfile.TemporaryDirectory(prefix="rdlm-cleanup-test-", dir=headed.shared.TEMP)
        self.addCleanup(self.temp.cleanup)
        self.run = Path(self.temp.name)
        self.config = self.run / "config"
        self.config.mkdir()
        self.context, self.driver, self.server = Mock(), Mock(), Mock()
        self.report = {"status": "passed", "checks": ["verified before cleanup"]}
        self.delete = patch.object(headed.winreg, "DeleteKey").start()
        self.command = patch.object(headed.subprocess, "run", return_value=Mock(returncode=0)).start()
        self.wait = patch.object(headed.shared, "wait_for").start()
        self.addCleanup(patch.stopall)

    def cleanup(self):
        with redirect_stdout(io.StringIO()):
            headed.cleanup_run(self.report, self.run, self.context, True,
                r"Software\RDLM\IsolatedTestOnly", self.driver, self.config,
                self.run / "bin", {"RDLM_CONFIG_DIR": str(self.config)}, self.server)
        saved = json.loads((self.run / "report.json").read_text(encoding="utf-8"))
        self.assertEqual(saved, self.report)
        self.assertEqual(saved["checks"], ["verified before cleanup"])
        self.driver.stop.assert_called_once()
        self.server.shutdown.assert_called_once()
        self.server.server_close.assert_called_once()
        return saved

    def test_registry_failure_still_stops_driver_and_saves_failed_report(self):
        self.delete.side_effect = PermissionError("QA key denied")
        saved = self.cleanup()
        self.assertEqual(saved["status"], "failed")
        self.assertFalse(saved.get("qa_host_removed", False))
        self.assertEqual(saved["cleanup_errors"][0]["step"], "qa_host")

    def test_driver_failure_still_closes_server_and_preserves_original_failure(self):
        self.report.update(status="failed", error="Foreign foreground; input stopped")
        self.driver.stop.side_effect = RuntimeError("driver stopped unexpectedly")
        saved = self.cleanup()
        self.assertEqual(saved["error"], "Foreign foreground; input stopped")
        self.assertEqual(saved["status"], "failed")
        self.assertEqual(saved["cleanup_errors"][0]["step"], "playwright")

    def test_exit_timeout_does_not_claim_shutdown_or_lose_report(self):
        (self.config / "app.port").write_text("12345", encoding="utf-8")
        self.command.side_effect = headed.subprocess.TimeoutExpired("isolated exit", 15)
        saved = self.cleanup()
        self.assertFalse(saved["isolated_app_stopped"])
        self.assertEqual(saved["status"], "failed")
        self.assertEqual(saved["cleanup_errors"][0]["step"], "isolated_app")

    def test_browser_and_server_failure_cannot_leave_a_passed_report(self):
        self.context.close.side_effect = RuntimeError("browser close failed")
        self.server.shutdown.side_effect = RuntimeError("server shutdown failed")
        saved = self.cleanup()
        self.assertEqual(saved["status"], "failed")
        self.assertEqual([entry["step"] for entry in saved["cleanup_errors"]],
                         ["browser", "fixture_shutdown"])

    def test_wait_timeout_is_recorded(self):
        (self.config / "app.port").write_text("12345", encoding="utf-8")
        self.wait.side_effect = TimeoutError("isolated shutdown not observed")
        saved = self.cleanup()
        self.assertEqual(saved["status"], "failed")
        self.assertFalse(saved["isolated_app_stopped"])
        self.assertIn("TimeoutError", saved["cleanup_errors"][0]["error"])

    def test_nonzero_exit_is_not_a_success(self):
        (self.config / "app.port").write_text("12345", encoding="utf-8")
        self.command.return_value.returncode = 1
        saved = self.cleanup()
        self.assertEqual(saved["status"], "failed")
        self.assertEqual(saved["exit_code"], 1)
        self.assertFalse(saved["isolated_app_stopped"])
        self.wait.assert_not_called()

    def test_successful_exit_uses_only_the_isolated_binary_and_environment(self):
        port = self.config / "app.port"
        port.write_text("12345", encoding="utf-8")

        def exit_successfully(*args, **kwargs):
            port.unlink()
            return Mock(returncode=0)

        self.command.side_effect = exit_successfully
        saved = self.cleanup()
        self.assertEqual(saved["status"], "passed")
        self.assertTrue(saved["isolated_app_stopped"])
        args, kwargs = self.command.call_args
        self.assertEqual(args[0], [str(self.run / "bin/rdlm.exe"), "exit"])
        self.assertEqual(kwargs["env"]["RDLM_CONFIG_DIR"], str(self.config))

    def test_report_write_failure_is_visible_on_stdout(self):
        with patch.object(Path, "write_text", side_effect=PermissionError("report write denied")):
            output = io.StringIO()
            with redirect_stdout(output):
                headed.cleanup_run(self.report, self.run, self.context, True,
                    r"Software\RDLM\IsolatedTestOnly", self.driver, self.config,
                    self.run / "bin", {}, self.server)
        saved = json.loads(output.getvalue())
        self.assertEqual(saved["status"], "failed")
        self.assertEqual(saved["cleanup_errors"][0]["step"], "report")
        self.server.server_close.assert_called_once()

    def test_already_removed_qa_key_is_clean(self):
        self.delete.side_effect = FileNotFoundError("already removed")
        saved = self.cleanup()
        self.assertTrue(saved["qa_host_removed"])
        self.assertTrue(saved["isolated_app_stopped"])
        self.assertEqual(saved["status"], "passed")


if __name__ == "__main__":
    unittest.main()
