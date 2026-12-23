"""Isolated native torrent smoke QA. Stop input immediately on foreign focus."""
import ctypes
from hashlib import file_digest, sha1, sha256
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile
from threading import Event, Thread
import argparse
import time
from urllib.parse import quote, urlsplit

from pywinauto import Desktop
from pywinauto.keyboard import send_keys
from pywinauto.timings import wait_until
from pywinauto.uia_defines import IUIA
from desktop_guard import DesktopGuard
from torrent_observer import PayloadWatch, SEEDING_ROW_TITLE_RE, SAVED_ROW_TITLE_RE, last_sample, multifile_cache

BASE = Path(__file__).resolve().parents[1]
ROOT = Path(tempfile.mkdtemp(prefix="rdlm-torrent-native-", dir=Path(os.environ["LOCALAPPDATA"]) / "Temp/opencode"))
ctypes.windll.user32.GetForegroundWindow.restype = ctypes.c_void_p
report = {"status": "running", "checks": [], "artifacts": str(ROOT)}
process = None
seeder = None
probe = None
parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("--transfer", action="store_true")
inspection = parser.add_mutually_exclusive_group()
inspection.add_argument("--inspect-ubuntu", action="store_true")
inspection.add_argument("--inspect-magnet", action="store_true")
inspection.add_argument("--review-during-picker", action="store_true")
inspection.add_argument("--offline-open", choices=["file", "folder"],
                        help="Verify a text fixture offline and hand it or its folder to Windows")
inspection.add_argument("--public-metainfo", type=Path, help="Transfer the verified Big Buck Bunny .torrent using public peers")
inspection.add_argument("--public-magnet", metavar="TRACKER_URL", help="Transfer Big Buck Bunny from its info hash and a public tracker")
parser.add_argument("--pickers", action="store_true")
parser.add_argument("--exit-retry", action="store_true")
parser.add_argument("--active-exit", action="store_true")
parser.add_argument("--interrupt-transfer", action="store_true")
parser.add_argument("--multifile", action="store_true")
parser.add_argument("--controls", action="store_true", help="Native seeding, speed caps, policy and upload persistence QA")
parser.add_argument("--theme", choices=["light", "dark"], default="light")
parser.add_argument("--bin-dir", type=Path, default=BASE / "target/debug",
                    help="Directory containing the GUI and CLI binaries under test")
parser.add_argument("--fixture-exe", type=Path, default=BASE / "target/debug/examples/local_fixture.exe",
                    help="Loopback seeder/probe executable (not part of the installer)")
args = parser.parse_args()
args.bin_dir = args.bin_dir.resolve()
args.fixture_exe = args.fixture_exe.resolve()
for executable in ["rdlm-gui.exe", "rdlm.exe"]:
    if not (args.bin_dir / executable).is_file():
        parser.error("Missing binary: " + str(args.bin_dir / executable))
if (args.transfer or args.inspect_magnet) and not args.fixture_exe.is_file():
    parser.error("Missing fixture: " + str(args.fixture_exe))
if (args.inspect_ubuntu or args.inspect_magnet or args.review_during_picker) and any((args.transfer, args.pickers, args.exit_retry)):
    parser.error("Inspection-only modes exclude transfer, pickers and exit retry")
if args.offline_open and (args.transfer or args.exit_retry):
    parser.error("Offline opening uses a separate text fixture")
if (args.public_metainfo or args.public_magnet) and (args.transfer or args.pickers or args.exit_retry):
    parser.error("Public peer QA uses its own transfer and destination")
if args.public_magnet:
    tracker = urlsplit(args.public_magnet)
    if tracker.scheme not in {"udp", "http", "https"} or not tracker.hostname or tracker.username is not None:
        parser.error("Supply an absolute UDP, HTTP or HTTPS tracker URL without credentials")
report["bin_dir"] = str(args.bin_dir)
report["fixture_exe"] = str(args.fixture_exe)
if args.multifile and not args.transfer:
    parser.error("--multifile requires --transfer")
if args.active_exit and (not args.transfer or args.exit_retry):
    parser.error("--active-exit requires --transfer and cannot combine with --exit-retry")
if args.interrupt_transfer and (not args.transfer or args.active_exit or args.exit_retry):
    parser.error("--interrupt-transfer requires --transfer and excludes other exit modes")
if args.controls and (not args.transfer or args.multifile or args.active_exit or args.interrupt_transfer or args.exit_retry):
    parser.error("--controls requires a single-file --transfer and excludes other exit modes")
report["theme"] = args.theme

CONSENT = "Saya setuju pengambilan metadata dan koneksi BitTorrent"
OPEN_TORRENT = "Buka torrent"
PEERS = "Peer tambahan saat resume (opsional, IP:port, pisahkan koma)"
SEED = "Lanjutkan seeding setelah selesai (torrent 1)"
DOWNLOAD = "Batas unduh torrent 1 (KiB/s)"
UPLOAD = "Batas unggah torrent 1 (KiB/s)"
EXPECTED = bytes([0x5a]) * (256 * 1024)
SOURCE = "Sumber: path .torrent lokal, URL HTTPS, atau magnet"
UBUNTU_FILE = "ubuntu-26.04.1-live-server-amd64.iso"
TEXT_FILE = f"{ROOT.name}.txt"
TEXT_CONTENT = b"RDM offline verification fixture.\r\n"
PUBLIC_INFO_HASH = "dd8255ecdc7ca55fb0bbf81323d87062db1f6d1c"
PUBLIC_METAINFO_SHA256 = "2a4d9fd18fe9cfcb147f3155bdcc60cf6ec6ad898575f9040479433fd6ecfbbe"
PUBLIC_FILES = {
    "Big Buck Bunny.en.srt": (140, "18e9b7280644d12f4e52c2c1ae12161713ec15760b9962e6e2c2eebaabd09f71"),
    "Big Buck Bunny.mp4": (276134947, "ae51005850b0ff757fe60c3dd7a12d754d3cd2397d87d939b55235e457f97658"),
    "poster.jpg": (310380, "d082c4ae86f4f8d323c4a03665cdec24c20ad0dcaddcfef1bcab073457a101ff"),
}


def inspect_remote(config, url, expected_files, cancel_before_retry=None):
    tab_to(SOURCE)
    for character in url:
        guard()
        send_keys("{%}" if character == "%" else character, pause=0.08)
    wait_until(8, 0.1, lambda: window.child_window(title=SOURCE, control_type="Edit").get_value() == url)
    assert window.child_window(title=CONSENT, control_type="CheckBox").get_toggle_state() == 0
    assert not window.child_window(title="Periksa metadata", control_type="Button").is_enabled()
    report["checks"].append("Remote source resets consent; inspection remains disabled")
    activate(CONSENT, "{SPACE}")
    activate("Periksa metadata", "{ENTER}")
    if cancel_before_retry:
        cancel_before_retry()
        activate("Batalkan inspeksi", "{ENTER}")
        window.child_window(title="Gagal: Inspeksi torrent dibatalkan", control_type="Text").wait("exists", timeout=10)
        assert all(not window.child_window(title=title, control_type="CheckBox").exists(timeout=0)
                   for title in expected_files)
        assert not (config / "torrents/1").exists()
        report["checks"].append("Cancel stops magnet inspection before metadata or checkpoint; retry uses same source")
        if window.child_window(title=CONSENT, control_type="CheckBox").get_toggle_state() == 0:
            activate(CONSENT, "{SPACE}")
        activate("Periksa metadata", "{ENTER}")
    for title in expected_files:
        window.child_window(title=title, control_type="CheckBox").wait("exists", timeout=30)
    guard()
    report["checks"].append("Consent enables remote inspection; expected filenames and displayed sizes match")
    torrent_root = config / "torrents"
    assert not torrent_root.exists() or not list(torrent_root.iterdir())
    report["checks"].append("Inspection alone creates no files in the torrent worker directory")
    native.capture_as_image().save(ROOT / "remote-metadata.png")
    close_gui(config)


def inspect_loopback_magnet(config):
    fixture = json.loads((ROOT / "seeder.json").read_text())
    peer_port = int(fixture["peer"].rsplit(":", 1)[1])
    announces = []
    release_first_request = Event()

    class Tracker(BaseHTTPRequestHandler):
        def do_GET(self):
            if not self.path.startswith("/announce?"):
                self.send_error(404)
                return
            announces.append(self.path)
            if len(announces) == 1:
                release_first_request.wait(timeout=30)
                return
            body = b"d8:intervali60e5:peers6:\x7f\x00\x00\x01" + peer_port.to_bytes(2, "big") + b"e"
            self.send_response(200)
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)

    with ThreadingHTTPServer(("127.0.0.1", 0), Tracker) as tracker:
        thread = Thread(target=tracker.serve_forever)
        thread.start()
        try:
            magnet = f"magnet:?xt=urn:btih:{fixture['info_hash']}&tr=http%3A%2F%2F127.0.0.1%3A{tracker.server_port}%2Fannounce"
            inspect_remote(config, magnet, ["fixture.bin (256.0 KiB)", "nested/skip.bin (96.0 KiB)",
                                            "nested/wanted.bin (192.0 KiB)"],
                           cancel_before_retry=lambda: wait_until(10, 0.1, lambda: len(announces) == 1))
            assert len(announces) >= 2
            report["checks"].append("Loopback tracker received metadata discovery request")
        finally:
            release_first_request.set()
            tracker.shutdown()
            thread.join()


def guard():
    if ctypes.windll.user32.GetForegroundWindow() != native.handle:
        raise AssertionError("Focus left isolated RDLM. Input stopped; no focus reclaim.")


def click(name, kind="Button"):
    control = window.child_window(title=name, control_type=kind)
    control.wait("visible", timeout=10)
    guard()
    control.click_input()


def launch():
    global process, native, window, log
    log = (ROOT / "native.log").open("a", encoding="utf-8")
    process = subprocess.Popen([str(args.bin_dir / "rdlm-gui.exe")], env=dict(os.environ, RDLM_CONFIG_DIR=str(ROOT / "config")), stdout=log, stderr=log)
    native = Desktop(backend="win32").window(process=process.pid, title_re="Reverse Download Manager.*")
    native.wait("visible", timeout=30)
    DesktopGuard.interactive()
    # Initial acquisition only. No subsequent focus reclaim is allowed.
    native.set_focus()
    window = Desktop(backend="uia").window(handle=native.handle)
    window.child_window(title="Pengaturan", control_type="Button").wait("exists", timeout=15)


def tab_to(name):
    for _ in range(24):
        guard()
        previous = IUIA().iuia.GetFocusedElement().CurrentName
        if previous == name:
            def ready():
                guard()
                focused = IUIA().iuia.GetFocusedElement()
                return (focused.CurrentName == name and focused.CurrentHasKeyboardFocus
                    and not focused.CurrentIsOffscreen)

            wait_until(8, 0.1, ready)
            return
        send_keys("{TAB}")
        wait_until(8, 0.1, lambda: IUIA().iuia.GetFocusedElement().CurrentName != previous)
    raise AssertionError("Keyboard cannot reach " + name)


def picker(name, title, path=None, while_open=None):
    tab_to(name)
    guard()
    send_keys("{ENTER}")
    dialog = Desktop(backend="win32").window(process=process.pid, title=title, class_name="#32770")
    dialog.wait("visible", timeout=15)

    def dialog_guard():
        if ctypes.windll.user32.GetForegroundWindow() != dialog.handle:
            raise AssertionError("Focus left RDLM picker. Input stopped; no focus reclaim.")

    dialog_guard()
    if while_open:
        while_open()
        dialog_guard()
    if path is None:
        send_keys("{ESC}")
    elif title == "Pilih folder tujuan kosong":
        dialog_guard()
        send_keys("%d")
        dialog_guard()
        send_keys(str(path), with_spaces=True)
        dialog_guard()
        send_keys("{ENTER}")
        confirm = Desktop(backend="uia").window(handle=dialog.handle).child_window(auto_id="1", control_type="Button")
        confirm.wait("enabled", timeout=10)
        dialog_guard()
        confirm.invoke()
    else:
        # Common Item Dialog filename field, independent of OS display language.
        field = Desktop(backend="uia").window(handle=dialog.handle).child_window(auto_id="1148", control_type="Edit")
        field.wait("visible", timeout=10)
        dialog_guard()
        field.set_edit_text(str(path))
        dialog_guard()
        send_keys("{ENTER}")
    dialog.wait_not("visible", timeout=15)
    wait_until(10, 0.1, lambda: window.child_window(title=name, control_type="Button").is_enabled())
    guard()


def open_saved_torrent():
    tab_to("Pengaturan")
    guard()
    send_keys("{ENTER}")
    window.child_window(title=OPEN_TORRENT, control_type="Button").wait("exists", timeout=10)
    tab_to(OPEN_TORRENT)
    guard()
    send_keys("{ENTER}")
    window.child_window(title_re=SAVED_ROW_TITLE_RE, control_type="Text").wait("exists", timeout=15)


def start_saved_torrent():
    tab_to("Saya setuju pengambilan metadata dan koneksi BitTorrent")
    guard()
    send_keys("{SPACE}")
    tab_to("Peer tambahan saat resume (opsional, IP:port, pisahkan koma)")
    guard()
    send_keys(json.loads((ROOT / "seeder.json").read_text())["peer"], with_spaces=True)
    tab_to("Mulai / lanjutkan")
    guard()
    send_keys("{ENTER}")


def activate(name, key="{ENTER}"):
    window.child_window(title=name).wait("enabled", timeout=10)
    tab_to(name)
    guard()
    send_keys(key)


def set_text(name, value):
    tab_to(name)
    field = window.child_window(title=name, control_type="Edit")
    text = str(value)
    if field.get_value() == text:
        return
    if field.get_value():
        guard()
        send_keys("^a")
        guard()
        send_keys("{BACKSPACE}")
        wait_until(3, 0.03, lambda: field.get_value() == "")
    for index, character in enumerate(text, 1):
        guard()
        assert field.has_keyboard_focus(), f"Fixture field lost focus: {name}"
        key = "{" + character + "}" if character in "^%+~(){}" else character
        send_keys(key, with_spaces=True)
        wait_until(3, 0.03, lambda: field.get_value() == text[:index])


def checkpoint():
    paths = sorted((ROOT / "config/torrents/1").glob("checkpoint-*.json"))
    return len(paths), json.loads(paths[-1].read_text())


def wait_checkpoint(generation):
    wait_until(15, 0.1, lambda: checkpoint()[0] == generation)
    return checkpoint()[1]


def expect_policy(seed, download, upload):
    saved = checkpoint()[1]
    assert saved["policy"] == {"seed_after_complete": seed, "download_bps": download * 1024, "upload_bps": upload * 1024}
    assert window.child_window(title=SEED, control_type="CheckBox").get_toggle_state() == int(seed)
    assert window.child_window(title=DOWNLOAD, control_type="Edit").get_value() == str(download)
    assert window.child_window(title=UPLOAD, control_type="Edit").get_value() == str(upload)
    return saved


def prepare_start(peer):
    set_text(PEERS, peer)
    tab_to("Mulai / lanjutkan")
    window.child_window(title="Mulai / lanjutkan", control_type="Button").wait("enabled", timeout=10)


def pause_and_save(completed=False):
    previous = checkpoint()[0]
    activate("Pause dan simpan")
    saved = wait_checkpoint(previous + 1)
    status = "Selesai" if completed else "Dijeda"
    window.child_window(title_re=rf"^{status} \| ", control_type="Text").wait("exists", timeout=15)
    wait_until(10, 0.05, lambda: not window.child_window(title="Pause dan simpan", control_type="Button").is_enabled())
    with (ROOT / "payload/fixture.bin").open("r+b") as payload:
        if completed:
            assert payload.read() == EXPECTED
    return saved


def save_policy():
    previous = checkpoint()[0]
    activate("Simpan pengaturan torrent")
    saved = wait_checkpoint(previous + 1)
    window.child_window(title="Pengaturan tersimpan. Start diperlukan untuk membuka sesi.",
        control_type="Text").wait("exists", timeout=15)
    return saved


def observe_for(seconds, assertion):
    deadline = time.monotonic() + seconds

    def check():
        guard()
        assertion()
        return time.monotonic() >= deadline

    wait_until(seconds + 2, 0.05, check)


def assert_equal(actual, expected):
    assert actual == expected, (actual, expected)


def close_gui(config):
    guard()
    stop_gui(config)


def stop_gui(config):
    stopped = subprocess.run([str(args.bin_dir / "rdlm.exe"), "exit"],
        env=dict(os.environ, RDLM_CONFIG_DIR=str(config)), capture_output=True,
        timeout=20, creationflags=subprocess.CREATE_NO_WINDOW)
    assert stopped.returncode == 0, stopped.stderr.decode("utf-8", errors="replace")
    process.wait(timeout=20)
    assert process.returncode == 0
    assert not (config / "app.port").exists()
    log.close()


def probe_sample():
    return last_sample(ROOT / "probe-stats.jsonl")


def wait_probe_disconnected():
    wait_until(10, 0.05, lambda: probe_sample() is not None and probe_sample()["live_peers"] == 0)
    content = (ROOT / "probe-payload/fixture.bin").read_bytes()
    observe_for(0.5, lambda: assert_equal((ROOT / "probe-payload/fixture.bin").read_bytes(), content))
    return probe_sample()


def expect_active_policy_locked():
    states = []
    for name, kind in [(SEED, "CheckBox"), (DOWNLOAD, "Edit"), (UPLOAD, "Edit"),
        ("Simpan pengaturan torrent", "Button"), ("Mulai / lanjutkan", "Button")]:
        control = window.child_window(title=name, control_type=kind).wrapper_object()
        states.append({"name": name, "enabled": control.is_enabled(),
            "offscreen": bool(control.element_info.element.CurrentIsOffscreen),
            "rect": str(control.rectangle())})
    assert not any(state["enabled"] for state in states), states


def run_controls(config, folder):
    global probe
    saved = expect_policy(False, 32, 32)
    assert saved["uploaded_bytes"] == 0
    report["checks"].append("New torrent persists 32 KiB/s payload caps, default seeding off and zero uploads")
    peer = json.loads((ROOT / "seeder.json").read_text())["peer"]
    prepare_start(peer)
    with PayloadWatch(folder / "fixture.bin", EXPECTED) as watch:
        guard()
        send_keys("{ENTER}")
        window.child_window(title_re=r"^Mengunduh \| ", control_type="Text").wait("exists", timeout=15)
        wait_until(15, 0.05, lambda: window.child_window(
            title_re=r"Peer sesi: [1-9]\d* aktif .* [1-9]\d* seeder aktif", control_type="Text").exists())
        expect_active_policy_locked()
        guard()
        native.capture_as_image().save(ROOT / "capped-download.png")
        wait_until(30, 0.05, watch.done)
        elapsed = watch.elapsed()
    assert elapsed >= 6.0, f"Download cap bypassed: {elapsed} seconds"
    report["download_seconds"] = elapsed
    window.child_window(title_re=r"^Selesai \| ", control_type="Text").wait("exists", timeout=15)
    window.child_window(title="Buka file", control_type="Button").wait("enabled", timeout=10)
    wait_checkpoint(3)
    report["checks"].append("Start from retained handle uses the manual loopback peer without restarting the GUI")
    report["checks"].append("Live peer and seeder counts are nonzero; active policy edits and Start are disabled")
    report["checks"].append("262144 download bytes match; independent clock measures 32 KiB/s cap and automatic completion")
    with (folder / "fixture.bin").open("r+b") as payload:
        assert payload.read() == EXPECTED
    report["checks"].append("Completion saves verified bytes and releases the file for read-write without closing the GUI")

    activate(SEED, "{SPACE}")
    save_policy()
    saved = expect_policy(True, 32, 32)
    assert saved["uploaded_bytes"] == 0 and (folder / "fixture.bin").read_bytes() == EXPECTED
    report["checks"].append("Seeding opt-in saves while paused, releases the session and preserves the payload")
    probe_log = (ROOT / "probe.log").open("w", encoding="utf-8")
    try:
        probe = subprocess.Popen([str(args.fixture_exe), str(ROOT), "--upload-probe"],
            stdout=probe_log, stderr=probe_log)
    finally:
        probe_log.close()
    wait_until(20, 0.1, lambda: (ROOT / "probe.json").exists() and probe_sample() is not None)
    receiver = ROOT / "probe-payload/fixture.bin"
    peer = json.loads((ROOT / "probe.json").read_text())["peer"]
    generation = checkpoint()[0]
    close_gui(config)
    launch()
    open_saved_torrent()
    expect_policy(True, 32, 32)
    assert window.child_window(title=CONSENT, control_type="CheckBox").get_toggle_state() == 0
    assert not window.child_window(title="Mulai / lanjutkan", control_type="Button").is_enabled()
    assert checkpoint()[0] == generation
    observe_for(0.5, lambda: assert_equal(probe_sample()["fetched_bytes"], 0))
    report["checks"].append("Saved seeding and caps survive a new GUI process, but consent resets and receiver gets zero bytes before Start")

    activate(CONSENT, "{SPACE}")
    intervals = []
    for index in range(2):
        previous = receiver.read_bytes().count(0x5a)
        prepare_start(peer)
        generation = checkpoint()[0]
        guard()
        send_keys("{ENTER}")
        window.child_window(title_re=SEEDING_ROW_TITLE_RE, control_type="Text").wait("exists", timeout=15)
        wait_until(15, 0.02, lambda: receiver.read_bytes().count(0x5a) > previous)
        assert receiver.read_bytes() != EXPECTED, "Upload completed before partial Pause; test inconclusive"
        expect_active_policy_locked()
        assert not window.child_window(title="Buka file", control_type="Button").exists(timeout=0)
        saved = pause_and_save(completed=True)
        window.child_window(title="Buka file", control_type="Button").wait("enabled", timeout=10)
        assert checkpoint()[0] == generation + 1
        sample = wait_probe_disconnected()
        uploaded = saved["uploaded_bytes"]
        assert uploaded > (intervals[-1] if intervals else 0)
        assert uploaded == sample["fetched_bytes"], "Stored uploads differ from receiver payload observations"
        intervals.append(uploaded)
        assert receiver.read_bytes() != EXPECTED, "Upload completed before the second resume; test inconclusive"
        observe_for(0.3, lambda: assert_equal(checkpoint()[1]["uploaded_bytes"], uploaded))
        report["checks"].append(f"Seeding interval {index + 1} uploads real bytes; Pause disconnects, stops payload and persists the exact observed total")
    guard()
    native.capture_as_image().save(ROOT / "seeding-paused.png")
    remaining = len(EXPECTED) - receiver.read_bytes().count(0x5a)
    assert remaining >= 64 * 1024, "Insufficient remaining payload for restored upload cap measurement"
    set_text(UPLOAD, "16")
    save_policy()
    saved = expect_policy(True, 32, 16)
    assert saved["uploaded_bytes"] == intervals[-1]
    report["checks"].append("Changing upload cap to 16 KiB/s while paused preserves the accumulated upload total without a live session")
    generation = checkpoint()[0]
    close_gui(config)
    launch()
    open_saved_torrent()
    saved = expect_policy(True, 32, 16)
    assert saved["uploaded_bytes"] == intervals[-1] and checkpoint()[0] == generation
    assert not window.child_window(title="Mulai / lanjutkan", control_type="Button").is_enabled()
    sample = wait_probe_disconnected()
    assert sample["fetched_bytes"] == intervals[-1]
    report["checks"].append("Second new GUI process restores 16 KiB/s cap and exact upload total offline, without automatic seeding")
    activate(CONSENT, "{SPACE}")
    prepare_start(peer)
    with PayloadWatch(receiver, EXPECTED) as watch:
        guard()
        send_keys("{ENTER}")
        window.child_window(title_re=SEEDING_ROW_TITLE_RE, control_type="Text").wait("exists", timeout=15)
        wait_until(30, 0.05, watch.done)
        elapsed = watch.elapsed()
    minimum = (remaining - 16 * 1024) / (16 * 1024) - 1.0
    assert elapsed >= minimum, f"Restored upload cap bypassed: {remaining} bytes in {elapsed} seconds"
    report["restored_upload"] = {"remaining_bytes": remaining, "seconds": elapsed, "minimum_seconds": minimum}
    wait_until(10, 0.1, lambda: (ROOT / "probe-result.json").exists())
    result = json.loads((ROOT / "probe-result.json").read_text())
    assert result["verified"] and result["stats"]["progress_bytes"] == len(EXPECTED)
    window.child_window(title_re=SEEDING_ROW_TITLE_RE, control_type="Text").wait("exists", timeout=10)
    expect_active_policy_locked()
    report["checks"].append("Restored 16 KiB/s upload cap is measured; receiver verifies all 262144 bytes and opted-in source remains Seeding")
    saved = pause_and_save(completed=True)
    sample = wait_probe_disconnected()
    assert saved["uploaded_bytes"] == sample["fetched_bytes"] == len(EXPECTED)
    intervals.append(saved["uploaded_bytes"])
    report["upload_totals"] = intervals
    report["checks"].append("Final Pause persists exactly 262144 observed upload bytes with no lost or duplicated interval")
    activate(CONSENT, "{SPACE}")
    activate(SEED, "{SPACE}")
    saved = save_policy()
    expect_policy(False, 32, 16)
    assert saved["uploaded_bytes"] == len(EXPECTED)
    report["checks"].append("Seeding can be disabled and saved without network consent; upload total remains unchanged")
    generation = checkpoint()[0]
    close_gui(config)
    launch()
    open_saved_torrent()
    saved = expect_policy(False, 32, 16)
    assert saved["uploaded_bytes"] == len(EXPECTED) and checkpoint()[0] == generation
    assert not window.child_window(title="Mulai / lanjutkan", control_type="Button").is_enabled()
    guard()
    native.capture_as_image().save(ROOT / "controls-final-offline.png")
    report["checks"].append("Disabled seeding, caps and total survive the final restart; Start still requires fresh consent")
    close_gui(config)
    assert checkpoint()[0] == generation
    (ROOT / "probe-stop").write_text("stop", encoding="utf-8")
    probe.wait(timeout=10)
    assert probe.returncode == 0
    report["checks"].append("All GUI exits are clean, offline exits add no checkpoints, instance port is removed and probe stops normally")


def shell_target_opened(target):
    handle = ctypes.windll.user32.GetForegroundWindow()
    if not handle or handle == native.handle:
        return False
    foreground = Desktop(backend="win32").window(handle=handle).wrapper_object()
    if target.is_file():
        assert foreground.class_name() == "Notepad++", "Unexpected foreground after Buka file; no focus reclaim"
        return target.name in foreground.window_text()

    assert foreground.class_name() == "CabinetWClass", "Unexpected foreground after Buka folder; no focus reclaim"
    from urllib.parse import unquote, urlsplit
    import win32com.client
    for item in win32com.client.Dispatch("Shell.Application").Windows():
        if item.HWND == handle:
            url = urlsplit(item.LocationURL)
            if url.scheme == "file" and Path(unquote(url.path).lstrip("/")) == target:
                return True
    return False


def run_offline_open(config, folder):
    payload = folder / TEXT_FILE
    close_gui(config)
    generation = checkpoint()[0]
    # The preallocated file is still the same file and length in the checkpoint.
    assert payload.read_bytes() != TEXT_CONTENT
    launch()
    open_saved_torrent()
    consent = window.child_window(title=CONSENT, control_type="CheckBox")
    start = window.child_window(title="Mulai / lanjutkan", control_type="Button")
    opener = window.child_window(title="Buka file", control_type="Button")
    assert consent.get_toggle_state() == 0 and not start.is_enabled() and not opener.exists(timeout=0)
    activate("Verifikasi ulang offline")
    window.child_window(title_re=r"^Data belum lengkap \| 0 B / ", control_type="Text").wait("exists", timeout=15)
    assert not opener.exists(timeout=0), "Incomplete verification enabled Buka file"
    assert checkpoint()[0] == generation, "Incomplete verification changed the journal"
    report["checks"].append("Keyboard verification finds zero matching bytes in the preallocated text payload")

    guard()
    payload.write_bytes(TEXT_CONTENT)
    tab_to("Verifikasi ulang offline")
    click("Verifikasi ulang offline")
    opener.wait("enabled", timeout=15)
    assert consent.get_toggle_state() == 0 and not start.is_enabled() and checkpoint()[0] == generation
    with payload.open("r+b") as released:
        assert released.read() == TEXT_CONTENT
    report["checks"].append("Mouse recheck enables Buka file offline and releases the file without writing a checkpoint")

    name = "Buka file" if args.offline_open == "file" else "Buka folder"
    target = payload if args.offline_open == "file" else folder
    tab_to(name)
    click(name)
    # The expected shell handoff is the final desktop input of this scenario.
    wait_until(10, 0.15, lambda: shell_target_opened(target))
    report["checks"].append(f"{name} opens the exact Windows fixture: {target.name}")
    stop_gui(config)
    assert checkpoint()[0] == generation


def run_public_transfer(config, folder):
    paused = window.child_window(title_re=r"^Dijeda \| ", control_type="Text")
    paused.wait("exists", timeout=15)
    seed = window.child_window(title=SEED, control_type="CheckBox")
    assert seed.get_toggle_state() == 0 and not checkpoint()[1]["policy"]["seed_after_complete"]
    assert window.child_window(title=PEERS, control_type="Edit").get_value() == ""
    report["checks"].append("Torrent is added paused with seeding off and no manually supplied peers")

    complete = window.child_window(title_re=r"^Selesai \| .*\(100\.0%\)$", control_type="Text")
    live_peer = window.child_window(title_re=r"^Peer sesi: [1-9]\d* aktif \|", control_type="Text")
    error = window.child_window(title_re=r"^Gagal: .*", control_type="Text")
    release = window.child_window(title="Buka file", control_type="Button")

    def finished():
        guard()
        if error.exists(timeout=0):
            raise AssertionError(error.window_text())
        if "peer_status" not in report and live_peer.exists(timeout=0):
            report["peer_status"] = live_peer.window_text()
        return complete.exists(timeout=0) and release.exists(timeout=0) and release.is_enabled()

    activate("Mulai / lanjutkan")
    wait_until(240, 0.15, finished)
    assert "peer_status" in report, "No live BitTorrent peer was observed"
    assert window.child_window(title="Peer: tidak aktif; jumlah peer sesi tidak tersedia.",
                               control_type="Text").exists(timeout=0)
    assert seed.get_toggle_state() == 0
    assert not checkpoint()[1]["policy"]["seed_after_complete"]
    report["checks"].append("A live peer was observed; GUI reaches 100% and releases the session without seeding")

    files = {path.name: path for path in folder.iterdir()}
    assert set(files) == PUBLIC_FILES.keys(), files
    verified = []
    for name, (size, digest) in PUBLIC_FILES.items():
        guard()
        path = files[name]
        assert path.stat().st_size == size, name
        with path.open("r+b") as payload:
            assert file_digest(payload, "sha256").hexdigest() == digest, name
        verified.append({"file": name, "bytes": size, "sha256": digest})
    report["files"] = verified
    report["checks"].append("All three released files match independent sizes and SHA-256 hashes")
    guard()
    native.capture_as_image().save(ROOT / "public-complete.png")
    close_gui(config)


def run():
    global seeder
    public_source = None
    if args.public_metainfo:
        contents = args.public_metainfo.read_bytes()
        assert sha256(contents).hexdigest() == PUBLIC_METAINFO_SHA256, "Unexpected .torrent fixture"
        public_source = ROOT / "big-buck-bunny.torrent"
        public_source.write_bytes(contents)
        report["public_source"] = "metainfo"
    elif args.public_magnet:
        public_source = f"magnet:?xt=urn:btih:{PUBLIC_INFO_HASH}&tr={quote(args.public_magnet, safe='')}"
        report["public_source"] = "magnet"
    config = ROOT / "config"
    config.mkdir()
    (config / "settings.json").write_text('{"apiEnabled":false}', encoding="utf-8")
    (config / "ui-theme.txt").write_text(args.theme, encoding="utf-8")
    if args.offline_open == "file":
        import winreg
        with winreg.OpenKey(winreg.HKEY_CURRENT_USER,
                r"Software\Microsoft\Windows\CurrentVersion\Explorer\FileExts\.txt\UserChoice") as key:
            assert winreg.QueryValueEx(key, "ProgId")[0].casefold() == r"applications\notepad++.exe", (
                "Expected existing .txt association to be Notepad++; no file was opened")
    if args.transfer or args.inspect_magnet:
        seeder = subprocess.Popen([str(args.fixture_exe), str(ROOT)] + (["--multifile"] if args.multifile or args.inspect_magnet else []), stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        wait_until(20, 0.1, lambda: (ROOT / "seeder.json").exists())
    launch()
    guard()
    send_keys("{TAB}")
    wait_until(8, 0.1, lambda: IUIA().iuia.GetFocusedElement().CurrentName == "Pengaturan")
    guard()
    send_keys("{ENTER}")
    control = window.child_window(title=OPEN_TORRENT, control_type="Button")
    control.wait("exists", timeout=10)
    wait_until(8, 0.1, lambda: window.child_window(title="Folder untuk unduhan baru", control_type="Edit").has_keyboard_focus())
    tab_to(OPEN_TORRENT)
    guard()
    send_keys("{ENTER}")
    window.child_window(title="Periksa metadata", control_type="Button").wait("exists", timeout=10)
    assert not window.child_window(title="Periksa metadata", control_type="Button").is_enabled()
    report["checks"].append("Metadata inspection disabled before consent")
    activate(CONSENT, "{SPACE}")
    wait_until(8, 0.1, lambda: window.child_window(title="Periksa metadata", control_type="Button").is_enabled())
    if args.inspect_ubuntu:
        inspect_remote(config, f"https://releases.ubuntu.com/26.04/{UBUNTU_FILE}.torrent",
                       [f"{UBUNTU_FILE} (2.7 GiB)"])
        return
    if args.inspect_magnet:
        inspect_loopback_magnet(config)
        return
    if args.review_during_picker:
        fixture = ROOT / "incoming.torrent"
        fixture.write_bytes(b"d4:infod6:lengthi1e4:name11:fixture.bin12:piece lengthi16384e6:pieces20:00000000000000000000ee")

        def submit_review():
            result = subprocess.run([str(args.bin_dir / "rdlm.exe"), "torrent", str(fixture)],
                env=dict(os.environ, RDLM_CONFIG_DIR=str(config)), capture_output=True, timeout=15,
                creationflags=subprocess.CREATE_NO_WINDOW)
            result.check_returncode()
            use = window.child_window(title="Pakai", control_type="Button")
            use.wait("exists", timeout=10)
            assert not use.is_enabled()
            window.child_window(title_re="Selesaikan proses torrent atau dialog pemilih dahulu.*",
                                control_type="Text").wait("exists", timeout=10)
            report["checks"].append("CLI review arrives while native picker owns focus; Use is disabled")

        picker("Pilih file .torrent", "Pilih file .torrent", while_open=submit_review)
        guard()
        assert window.child_window(title=SOURCE, control_type="Edit").get_value() == ""
        send_keys("{ESC}")
        window.child_window(title="Pakai", control_type="Button").wait("enabled", timeout=10)
        report["checks"].append("Cancelling picker preserves source draft; closing panel unlocks pending review")
        activate("Pakai", "{ENTER}")
        source = window.child_window(title=SOURCE, control_type="Edit")
        wait_until(8, 0.1, lambda: source.get_value() == str(fixture))
        assert not window.child_window(title="Periksa metadata", control_type="Button").is_enabled()
        report["checks"].append("Using pending review fills the draft and requires fresh consent before inspecting")
        close_gui(config)
        return
    fixture = ROOT / "fixture.torrent"
    filename = "fixture.bin"
    if public_source:
        fixture = public_source
        report["info_hash"] = PUBLIC_INFO_HASH
    elif args.offline_open:
        filename = TEXT_FILE
        header = f"d4:infod6:lengthi{len(TEXT_CONTENT)}e4:name{len(filename)}:{filename}12:piece lengthi16384e6:pieces20:"
        fixture.write_bytes(header.encode("ascii") + sha1(TEXT_CONTENT).digest() + b"ee")
    elif not args.transfer:
        fixture.write_bytes(b"d4:infod6:lengthi1e4:name11:fixture.bin12:piece lengthi16384e6:pieces20:00000000000000000000ee")
    source = window.child_window(title="Sumber: path .torrent lokal, URL HTTPS, atau magnet", control_type="Edit")
    if args.pickers:
        picker("Pilih file .torrent", "Pilih file .torrent")
        picker("Pilih file .torrent", "Pilih file .torrent", fixture)
        wait_until(8, 0.1, lambda: source.get_value() == str(fixture))
        report["checks"].append("Native source picker cancels, then selects fixture without inspecting automatically")
    else:
        set_text(SOURCE, fixture)
    wait_until(8, 0.1, lambda: source.get_value() == str(fixture))
    assert window.child_window(title=CONSENT, control_type="CheckBox").get_toggle_state() == 0
    assert not window.child_window(title="Periksa metadata", control_type="Button").is_enabled()
    report["checks"].append("Changing source resets consent and leaves inspection disabled")
    activate(CONSENT, "{SPACE}")
    window.child_window(title="Periksa metadata", control_type="Button").wait("enabled", timeout=10)
    tab_to("Periksa metadata")
    guard()
    send_keys("{ENTER}")
    if public_source:
        checks = [window.child_window(title_re=rf"^{re.escape(name)} \(.*\)$", control_type="CheckBox")
                  for name in PUBLIC_FILES]
        error = window.child_window(title_re=r"^Gagal: .*", control_type="Text")

        def metadata_ready():
            guard()
            if error.exists(timeout=0):
                raise AssertionError(error.window_text())
            return all(control.exists(timeout=0) and control.get_toggle_state() == 1 for control in checks)

        wait_until(75, 0.15, metadata_ready)
        assert not (config / "torrents/1").exists()
        report["checks"].append("Consent enables inspection of the three selected public files without saving a record")
    else:
        window.child_window(title_re=rf"{re.escape(filename)} \(.*\)", control_type="CheckBox").wait("exists", timeout=15)
        report["checks"].append("Consent enables inspection; local fixture metadata lists file")
    selected_indices = None
    if args.multifile:
        skip = window.child_window(title_re=r"nested/skip.bin \(.*\)", control_type="CheckBox")
        wanted = window.child_window(title_re=r"nested/wanted.bin \(.*\)", control_type="CheckBox")
        skip.wait("exists", timeout=10)
        wanted.wait("exists", timeout=10)
        tab_to(skip.window_text())
        guard()
        send_keys("{SPACE}")
        wait_until(8, 0.1, lambda: skip.get_toggle_state() == 0)
        assert wanted.get_toggle_state() == 1
        report["checks"].append("Multifile metadata lists nested files; keyboard deselects skip.bin only")
    folder = ROOT / (f"{ROOT.name}-files" if args.offline_open else "payload")
    folder.mkdir()
    if args.pickers:
        picker("Pilih folder tujuan", "Pilih folder tujuan kosong")
        picker("Pilih folder tujuan", "Pilih folder tujuan kosong", folder)
        target = window.child_window(title="Folder tujuan absolut, harus sudah tersedia dan kosong", control_type="Edit")
        wait_until(8, 0.1, lambda: target.get_value() == str(folder))
        report["checks"].append("Native folder picker cancels, then selects empty destination")
    guard()
    window.print_control_identifiers(filename=str(ROOT / "metadata-uia.txt"))
    native.capture_as_image().save(ROOT / "metadata.png")
    for _ in range(16):
        guard()
        current = IUIA().iuia.GetFocusedElement().CurrentName
        if current == "Folder tujuan absolut, harus sudah tersedia dan kosong":
            break
        send_keys("{TAB}")
        wait_until(8, 0.1, lambda: IUIA().iuia.GetFocusedElement().CurrentName != current)
    assert IUIA().iuia.GetFocusedElement().CurrentName == "Folder tujuan absolut, harus sudah tersedia dan kosong"
    if not args.pickers:
        set_text("Folder tujuan absolut, harus sudah tersedia dan kosong", folder)
    target = window.child_window(title="Folder tujuan absolut, harus sudah tersedia dan kosong", control_type="Edit")
    report["folder_after_typing"] = target.get_value()
    if args.controls:
        set_text("Batas unduh torrent baru (KiB/s)", "32")
        set_text("Batas unggah torrent baru (KiB/s)", "32")
    guard()
    tab_to("Tambahkan dalam keadaan paused")
    report["before_add"] = {
        "folder": target.get_value(), "expected_folder": str(folder),
        "folder_exists": folder.exists(), "folder_entries": [entry.name for entry in folder.iterdir()],
        "source": source.get_value(), "focused_name": IUIA().iuia.GetFocusedElement().CurrentName,
    }
    assert report["before_add"]["folder"] == str(folder), report["before_add"]
    guard()
    send_keys("{ENTER}")

    def added_record():
        if (config / "torrents/1/record.json").exists():
            return True
        error = window.child_window(title_re="Gagal: .*", control_type="Text")
        if error.exists():
            raise AssertionError(error.window_text())
        return False

    wait_until(15, 0.1, added_record)
    assert len(list((config / "torrents/1").glob("checkpoint-*.json"))) == 1
    report["checks"].append("Add creates paused payload and initial checkpoint")
    if public_source:
        run_public_transfer(config, folder)
        return
    if args.offline_open:
        assert (folder / filename).stat().st_size == len(TEXT_CONTENT)
        run_offline_open(config, folder)
        return
    assert (folder / filename).stat().st_size == (256 * 1024 if args.transfer else 1)
    if args.multifile:
        initial = checkpoint()[1]
        selected_indices = initial["selected"]
        multifile_cache(folder, initial)
        report["checks"].append("Initial v2 checkpoint preserves two selected files, full-length cache receipt and no skipped output")
    if args.controls:
        run_controls(config, folder)
        return
    guard()
    native.capture_as_image().save(ROOT / "torrent-empty.png")
    guard()
    send_keys("{ESC}")
    window.child_window(title="Periksa metadata", control_type="Button").wait_not("exists", timeout=10)
    report["checks"].append("Escape closes torrent panel")
    guard()
    process.terminate()
    process.wait(timeout=15)
    log.close()
    launch()
    guard()
    send_keys("{TAB}")
    wait_until(8, 0.1, lambda: IUIA().iuia.GetFocusedElement().CurrentName == "Pengaturan")
    guard()
    send_keys("{ENTER}")
    control = window.child_window(title=OPEN_TORRENT, control_type="Button")
    control.wait("exists", timeout=10)
    for _ in range(12):
        guard()
        if IUIA().iuia.GetFocusedElement().CurrentName == OPEN_TORRENT:
            break
        previous = IUIA().iuia.GetFocusedElement().CurrentName
        send_keys("{TAB}")
        wait_until(8, 0.1, lambda: IUIA().iuia.GetFocusedElement().CurrentName != previous)
    guard()
    send_keys("{ENTER}")
    window.child_window(title_re=SAVED_ROW_TITLE_RE, control_type="Text").wait("exists", timeout=15)
    assert not window.child_window(title="Mulai / lanjutkan", control_type="Button").is_enabled()
    assert len(list((config / "torrents/1").glob("checkpoint-*.json"))) == 1
    report["checks"].append("New GUI process restores offline row; consent resets; no new checkpoint before start")
    guard()
    native.capture_as_image().save(ROOT / "restart-offline.png")
    tab_to("Saya setuju pengambilan metadata dan koneksi BitTorrent")
    guard()
    send_keys("{SPACE}")
    if args.transfer:
        tab_to("Peer tambahan saat resume (opsional, IP:port, pisahkan koma)")
        guard()
        send_keys(json.loads((ROOT / "seeder.json").read_text())["peer"], with_spaces=True)
    tab_to("Mulai / lanjutkan")
    guard()
    send_keys("{ENTER}")
    window.child_window(title_re=r"^Mengunduh \| ", control_type="Text").wait("exists", timeout=15)
    report["checks"].append("Keyboard Start restores session after renewed consent")
    extra_checkpoints = 0
    if args.active_exit or args.interrupt_transfer:
        def partial_payload():
            content = (folder / "fixture.bin").read_bytes()
            count = content.count(0x5a)
            return 0 < count < len(content)

        wait_until(20, 0.02, partial_payload)
        guard()
        if args.interrupt_transfer:
            process.kill()
        else:
            stopped = subprocess.run([str(args.bin_dir / "rdlm.exe"), "exit"],
                env=dict(os.environ, RDLM_CONFIG_DIR=str(config)), capture_output=True, timeout=20)
            assert stopped.returncode == 0
        process.wait(timeout=20)
        if args.interrupt_transfer:
            assert process.returncode != 0
        else:
            assert process.returncode == 0
        assert partial_payload(), "Transfer finished before active-exit checkpoint; test inconclusive"
        assert len(list((config / "torrents/1").glob("checkpoint-*.json"))) == (1 if args.interrupt_transfer else 2)
        if not args.interrupt_transfer:
            assert not (config / "app.port").exists()
        report["checks"].append("Forced termination during partial transfer preserves initial checkpoint" if args.interrupt_transfer else "Normal exit during partial payload saves checkpoint and stops process cleanly")
        log.close()
        launch()
        open_saved_torrent()
        assert not window.child_window(title="Mulai / lanjutkan", control_type="Button").is_enabled()
        assert partial_payload()
        start_saved_torrent()
        report["checks"].append("Restart after interrupted transfer stays offline until renewed consent and Start" if args.interrupt_transfer else "Restart after active exit stays offline until renewed consent and Start")
        extra_checkpoints = 0 if args.interrupt_transfer else 1
    if args.transfer:
        wait_until(40, 0.1, lambda: (folder / "fixture.bin").read_bytes() == bytes([0x5a]) * (256 * 1024))
        window.child_window(title_re=r"^Selesai \| ", control_type="Text").wait("exists", timeout=15)
        with (folder / "fixture.bin").open("r+b") as payload:
            assert payload.read() == EXPECTED
        report["checks"].append("Loopback transfer matches all 262144 bytes and releases the file for read-write")
        if args.multifile:
            assert (folder / "nested/wanted.bin").read_bytes() == bytes([0x53]) * 196613
            saved = json.loads(sorted((config / "torrents/1").glob("checkpoint-*.json"))[-1].read_text())
            cache = multifile_cache(folder, saved)
            assert cache.read_bytes() != bytes([0x42]) * 98307
            report["checks"].append("Nested selected payload matches all 196613 bytes after restart; skipped output is absent and cache is not fully downloaded")
    elif not args.exit_retry:
        pause_and_save()
        report["checks"].append("Keyboard Pause stops session activity, publishes the next checkpoint and releases the file")
        guard()
        native.capture_as_image().save(ROOT / "resume-paused.png")
    if args.exit_retry:
        journal = config / "torrents/1"
        unavailable = config / "torrents/1-unavailable"
        journal.rename(unavailable)
    stopped = subprocess.run([str(args.bin_dir / "rdlm.exe"), "exit"],
        env=dict(os.environ, RDLM_CONFIG_DIR=str(config)), capture_output=True, timeout=20)
    assert stopped.returncode == 0, stopped.stderr.decode("utf-8", errors="replace")
    if args.exit_retry:
        window.child_window(title="Coba simpan lagi", control_type="Button").wait("exists", timeout=15)
        assert process.poll() is None
        assert len(list(unavailable.glob("checkpoint-*.json"))) == 1
        guard()
        native.capture_as_image().save(ROOT / "exit-save-failed.png")
        unavailable.rename(journal)
        tab_to("Coba simpan lagi")
        guard()
        send_keys("{ENTER}")
        report["checks"].append("Failed exit checkpoint keeps GUI alive; repair and keyboard retry save successfully")
    process.wait(timeout=20)
    assert process.returncode == 0
    assert checkpoint()[0] == 2 + extra_checkpoints
    if args.multifile:
        checkpoints = sorted((config / "torrents/1").glob("checkpoint-*.json"))
        for path in checkpoints:
            saved = json.loads(path.read_text())
            assert saved["selected"] == selected_indices
            multifile_cache(folder, saved)
        report["checks"].append("Selection, v2 layout and exact receipt lengths survive every checkpoint through final shutdown")
    assert not (config / "app.port").exists()
    report["checks"].append("Normal RPC exit joins the torrent worker and removes the instance port; saved checkpoints remain intact")
try:
    run()
    report["status"] = "passed"
except Exception as error:
    report["status"] = "failed"
    report["error"] = repr(error)
    if process and process.poll() is None and "native" in globals():
        try:
            guard()
            focused = IUIA().iuia.GetFocusedElement()
            report["failure_focus"] = {"name": focused.CurrentName, "type": focused.CurrentControlType,
                "enabled": bool(focused.CurrentIsEnabled), "keyboard_focus": bool(focused.CurrentHasKeyboardFocus)}
            fixture_fields = {"Sumber: path .torrent lokal, URL HTTPS, atau magnet",
                "Folder tujuan absolut, harus sudah tersedia dan kosong", PEERS, DOWNLOAD, UPLOAD,
                "Batas unduh torrent baru (KiB/s)", "Batas unggah torrent baru (KiB/s)"}
            report["failure_inputs"] = [{"name": field.window_text(), "value": field.get_value()}
                for field in window.descendants(control_type="Edit") if field.window_text() in fixture_fields]
            native.capture_as_image().save(ROOT / "failure.png")
            window.print_control_identifiers(filename=str(ROOT / "failure-uia.txt"))
        except Exception as capture_error:
            report["capture_error"] = repr(capture_error)
    raise
finally:
    if probe and probe.poll() is None:
        probe.terminate()
        probe.wait(timeout=15)
    if seeder and seeder.poll() is None:
        seeder.terminate()
        seeder.wait(timeout=15)
    if process and process.poll() is None:
        process.terminate()
        process.wait(timeout=15)
    if "log" in globals():
        log.close()
    (ROOT / "report.json").write_text(json.dumps(report, indent=2), encoding="utf-8")
    print(json.dumps(report, indent=2), flush=True)
