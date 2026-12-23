"""Foreground ownership for isolated headed QA; never reclaim foreign focus."""

import ctypes
from ctypes import wintypes
from pathlib import Path


def descends_from(pid, parents, roots):
    seen = set()
    while pid and pid not in seen:
        if pid in roots:
            return True
        seen.add(pid)
        pid = parents.get(pid, 0)
    return False


class DesktopGuard:
    def __init__(self, browser_pid, binary_dir):
        self.browser_pid = browser_pid
        self.binary_dir = Path(binary_dir).resolve()

    @staticmethod
    def interactive():
        user = ctypes.windll.user32
        user.OpenInputDesktop.restype = wintypes.HANDLE
        user.OpenInputDesktop.argtypes = [wintypes.DWORD, wintypes.BOOL, wintypes.DWORD]
        handle = user.OpenInputDesktop(0, False, 1)
        if not handle:
            raise AssertionError("Windows desktop is not interactive; unlock it before QA")
        try:
            name = ctypes.create_unicode_buffer(256)
            needed = wintypes.DWORD()
            user.GetUserObjectInformationW.argtypes = [wintypes.HANDLE, ctypes.c_int,
                wintypes.LPVOID, wintypes.DWORD, ctypes.POINTER(wintypes.DWORD)]
            if not user.GetUserObjectInformationW(handle, 2, name, ctypes.sizeof(name), ctypes.byref(needed)):
                raise ctypes.WinError()
            if name.value.casefold() != "default":
                raise AssertionError("Input desktop is not Default; no QA input is allowed")
        finally:
            user.CloseDesktop.argtypes = [wintypes.HANDLE]
            user.CloseDesktop(handle)

    @staticmethod
    def parents():
        class Entry(ctypes.Structure):
            _fields_ = [("size", wintypes.DWORD), ("usage", wintypes.DWORD),
                ("pid", wintypes.DWORD), ("heap", ctypes.c_size_t),
                ("module", wintypes.DWORD), ("threads", wintypes.DWORD),
                ("parent", wintypes.DWORD), ("priority", wintypes.LONG),
                ("flags", wintypes.DWORD), ("exe", wintypes.WCHAR * 260)]
        kernel = ctypes.windll.kernel32
        kernel.CreateToolhelp32Snapshot.restype = wintypes.HANDLE
        snapshot = kernel.CreateToolhelp32Snapshot(2, 0)
        if snapshot == ctypes.c_void_p(-1).value:
            raise ctypes.WinError()
        kernel.Process32FirstW.argtypes = [wintypes.HANDLE, ctypes.POINTER(Entry)]
        kernel.Process32NextW.argtypes = [wintypes.HANDLE, ctypes.POINTER(Entry)]
        kernel.CloseHandle.argtypes = [wintypes.HANDLE]
        try:
            entry = Entry(size=ctypes.sizeof(Entry))
            result = {}
            more = kernel.Process32FirstW(snapshot, ctypes.byref(entry))
            while more:
                result[entry.pid] = entry.parent
                more = kernel.Process32NextW(snapshot, ctypes.byref(entry))
            return result
        finally:
            kernel.CloseHandle(snapshot)

    @staticmethod
    def image_path(pid):
        kernel = ctypes.windll.kernel32
        kernel.OpenProcess.restype = wintypes.HANDLE
        handle = kernel.OpenProcess(0x1000, False, pid)
        if not handle:
            return None
        kernel.QueryFullProcessImageNameW.argtypes = [wintypes.HANDLE, wintypes.DWORD,
            wintypes.LPWSTR, ctypes.POINTER(wintypes.DWORD)]
        kernel.CloseHandle.argtypes = [wintypes.HANDLE]
        try:
            name = ctypes.create_unicode_buffer(32768)
            size = wintypes.DWORD(len(name))
            if kernel.QueryFullProcessImageNameW(handle, 0, name, ctypes.byref(size)):
                return Path(name.value).resolve()
            return None
        finally:
            kernel.CloseHandle(handle)

    def owns(self, pid):
        if descends_from(pid, self.parents(), {self.browser_pid}):
            return True
        image = self.image_path(pid)
        return image is not None and image.parent == self.binary_dir

    def require(self):
        self.interactive()
        user = ctypes.windll.user32
        user.GetForegroundWindow.restype = wintypes.HWND
        handle = user.GetForegroundWindow()
        pid = wintypes.DWORD()
        user.GetWindowThreadProcessId.argtypes = [wintypes.HWND, ctypes.POINTER(wintypes.DWORD)]
        user.GetWindowThreadProcessId(handle, ctypes.byref(pid))
        if not handle or not self.owns(pid.value):
            raise AssertionError(f"Foreground PID {pid.value} is outside isolated browser PID {self.browser_pid}; input stopped")
        return handle
