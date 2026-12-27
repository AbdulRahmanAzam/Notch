"""Puts Notch where Windows programs live and starts it. The program itself is Notch.exe, written in Rust."""

import filecmp
import os
import shutil
import subprocess
import sys
from pathlib import Path

PACKED = Path(__file__).with_name("Notch.exe")
USAGE = """notch               start Notch, or open it if it is running
notch --uninstall   remove the program (your tasks are kept)"""


def _home() -> Path:
    return Path(os.environ["LOCALAPPDATA"]) / "Programs" / "Notch"


def _close(exe: Path) -> None:
    """Asks a running Notch to save and end, and waits for it. Only the one started from `exe`."""
    import ctypes
    from ctypes import wintypes as w

    user, kernel = ctypes.WinDLL("user32"), ctypes.WinDLL("kernel32")
    user.FindWindowExW.restype = w.HWND
    user.FindWindowExW.argtypes = [w.HWND, w.HWND, w.LPCWSTR, w.LPCWSTR]
    user.GetWindowThreadProcessId.argtypes = [w.HWND, ctypes.POINTER(w.DWORD)]
    user.PostMessageW.argtypes = [w.HWND, w.UINT, w.WPARAM, w.LPARAM]
    kernel.OpenProcess.restype = w.HANDLE
    kernel.OpenProcess.argtypes = [w.DWORD, w.BOOL, w.DWORD]
    kernel.QueryFullProcessImageNameW.argtypes = [w.HANDLE, w.DWORD, w.LPWSTR, ctypes.POINTER(w.DWORD)]
    kernel.WaitForSingleObject.argtypes = [w.HANDLE, w.DWORD]
    kernel.CloseHandle.argtypes = [w.HANDLE]

    found, window = [], None
    while True:
        window = user.FindWindowExW(None, window, "NotchHost", None)
        if not window:
            break
        found.append(window)
    for window in found:
        pid = w.DWORD()
        user.GetWindowThreadProcessId(window, ctypes.byref(pid))
        process = kernel.OpenProcess(0x101000, False, pid.value)  # to wait for it, and to see its path
        if not process:
            continue
        try:
            path, size = ctypes.create_unicode_buffer(32768), w.DWORD(32768)
            known = kernel.QueryFullProcessImageNameW(process, 0, path, ctypes.byref(size))
            if known and os.path.normcase(path.value) == os.path.normcase(str(exe)):
                user.PostMessageW(window, 0x10, 0, 0)  # WM_CLOSE
                kernel.WaitForSingleObject(process, 10_000)
        finally:
            kernel.CloseHandle(process)


def install() -> Path:
    """Copies the program out of the Python folder, so that pip can update the package while Notch is running."""
    exe = _home() / "Notch.exe"
    if not (exe.is_file() and filecmp.cmp(PACKED, exe, shallow=False)):
        exe.parent.mkdir(parents=True, exist_ok=True)
        _close(exe)
        new = exe.with_suffix(".new")
        shutil.copyfile(PACKED, new)
        os.replace(new, exe)
    return exe


def uninstall() -> None:
    import winreg

    exe = _home() / "Notch.exe"
    _close(exe)
    try:
        with winreg.OpenKey(winreg.HKEY_CURRENT_USER, r"Software\Microsoft\Windows\CurrentVersion\Run", 0, winreg.KEY_SET_VALUE | winreg.KEY_QUERY_VALUE) as run:
            if str(exe).lower() in str(winreg.QueryValueEx(run, "Notch")[0]).lower():
                winreg.DeleteValue(run, "Notch")
    except FileNotFoundError:
        pass
    exe.unlink(missing_ok=True)
    try:
        exe.parent.rmdir()
    except OSError:
        pass  # not there, or something else is in it


def main() -> None:
    args = sys.argv[1:]
    if sys.platform != "win32":
        sys.exit("Notch only runs on Windows.")
    try:
        if args == ["--uninstall"]:
            uninstall()
            print("Notch is removed. Your tasks are still in", Path(os.environ["LOCALAPPDATA"]) / "Notch")
            print("To remove the Python package too: pip uninstall winnotch")
        elif args:
            print(USAGE)
            sys.exit(0 if args[0] in ("-h", "--help") else 2)
        else:
            exe = install()
            subprocess.Popen([str(exe)], cwd=str(exe.parent), close_fds=True, creationflags=0x8 | 0x200)  # on its own
            print("Notch is at the top of your screen. Alt+Space opens and closes it.")
    except OSError as e:
        sys.exit(f"That did not work: {e}")
