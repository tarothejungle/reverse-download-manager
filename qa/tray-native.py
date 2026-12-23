"""Exercise RDLM tray lifecycle against an isolated config, not user downloads."""
import ctypes
import json
import os
from pathlib import Path
import subprocess
import tempfile
import time
from pywinauto import Desktop

exe = Path(__file__).resolve().parents[1] / 'target/debug/rdlm-gui.exe'
root = Path(tempfile.mkdtemp(prefix='rdlm-tray-qa-'))
(root / 'settings.json').write_text(json.dumps({'apiEnabled': False}))
env = dict(os.environ, RDLM_CONFIG_DIR=str(root))
process = subprocess.Popen([str(exe)], env=env)
try:
    window = Desktop(backend='win32').window(process=process.pid, title_re='Reverse Download Manager.*')
    window.wait('visible', timeout=30)
    time.sleep(2)
    handle = window.handle
    ctypes.windll.user32.PostMessageW(handle, 0x0010, 0, 0)
    time.sleep(2)
    assert process.poll() is None, 'X terminated engine instead of hiding window'
    assert not ctypes.windll.user32.IsWindowVisible(handle), 'X did not hide window'
    print('PASS: X hides window; process remains alive')
    desktop = Desktop(backend='uia')
    taskbars = desktop.windows(class_name='Shell_TrayWnd')
    if not taskbars:
        print('SKIP: Windows taskbar unavailable on automation desktop; tray click not verified')
        cli = exe.with_name('rdlm.exe')
        subprocess.run([str(cli), 'exit'], env=env, check=True, timeout=15)
        assert process.wait(timeout=15) == 0
        print('PASS: RPC exit shuts down hidden instance cleanly')
        raise SystemExit(0)
    tray = taskbars[0]
    icons = [item for item in tray.descendants() if 'Reverse Download Manager' in item.window_text()]
    if not icons:
        buttons = [item for item in tray.descendants(control_type='Button')
                   if 'hidden' in item.window_text().lower() or 'tersembunyi' in item.window_text().lower() or 'overflow' in item.window_text().lower()]
        if not buttons:
            print('SKIP: notification area unavailable through UIA; tray click not verified')
            subprocess.run([str(exe.with_name('rdlm.exe')), 'exit'], env=env, check=True, timeout=15)
            assert process.wait(timeout=15) == 0
            print('PASS: RPC exit shuts down hidden instance cleanly')
            raise SystemExit(0)
        buttons[0].click_input()
        time.sleep(1)
        icons = [item for item in desktop.descendants(control_type='Button')
                 if 'Reverse Download Manager' in item.window_text()]
    assert icons, 'RDLM tray icon not found'
    icons[0].click_input()
    window.wait('visible', timeout=10)
    print('PASS: tray click restores window')
    icons[0].click_input(button='right')
    time.sleep(1)
    menu = Desktop(backend='win32').window(class_name='#32768')
    menu.menu().get_menu_path('Keluar')[0].click_input()
    assert process.wait(timeout=15) == 0
    print('PASS: tray Keluar shuts down cleanly')
finally:
    if process.poll() is None:
        process.terminate()
        process.wait(timeout=10)
