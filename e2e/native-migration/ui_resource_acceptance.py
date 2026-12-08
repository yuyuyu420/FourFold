"""Exercise keyboard navigation and repeated GDI painting on an isolated native build."""
import argparse
import ctypes
import hashlib
import json
import os
import shutil
import subprocess
from ctypes import wintypes as W
from pathlib import Path

import ui_acceptance as ui

U = ui.U
K = ctypes.WinDLL('kernel32', use_last_error=True)
K.OpenProcess.argtypes = [W.DWORD, W.BOOL, W.DWORD]
K.OpenProcess.restype = W.HANDLE
K.CloseHandle.argtypes = [W.HANDLE]
U.GetGuiResources.argtypes = [W.HANDLE, W.DWORD]
U.GetGuiResources.restype = W.DWORD
U.RedrawWindow.argtypes = [W.HWND, ctypes.c_void_p, ctypes.c_void_p, W.UINT]
U.SetForegroundWindow.argtypes = [W.HWND]
U.GetForegroundWindow.restype = W.HWND
U.ShowWindow.argtypes = [W.HWND, ctypes.c_int]
U.BringWindowToTop.argtypes = [W.HWND]
U.SetActiveWindow.argtypes = [W.HWND]
U.SetActiveWindow.restype = W.HWND
U.AttachThreadInput.argtypes = [W.DWORD, W.DWORD, W.BOOL]
U.SetFocus.argtypes = [W.HWND]
U.SetFocus.restype = W.HWND
K.GetCurrentThreadId.restype = W.DWORD


class GuiThread(ctypes.Structure):
    _fields_ = [('size', W.DWORD), ('flags', W.DWORD), ('active', W.HWND), ('focus', W.HWND),
                ('capture', W.HWND), ('menu_owner', W.HWND), ('move_size', W.HWND),
                ('caret', W.HWND), ('caret_rect', ui.Rect)]


U.GetGUIThreadInfo.argtypes = [W.DWORD, ctypes.POINTER(GuiThread)]


def resources(handle):
    return dict(gdi=int(U.GetGuiResources(handle, 0)), user=int(U.GetGuiResources(handle, 1)))


def focus(thread):
    info = GuiThread()
    info.size = ctypes.sizeof(info)
    if not U.GetGUIThreadInfo(thread, ctypes.byref(info)):
        raise ctypes.WinError(ctypes.get_last_error())
    return info.focus


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('exe', type=Path)
    parser.add_argument('output', type=Path)
    parser.add_argument('--dark', action='store_true')
    parser.add_argument('--toggle-cycles', type=int, default=0)
    args = parser.parse_args()
    out = args.output.resolve()
    out.mkdir(parents=True, exist_ok=False)
    app = out/'FourLayerExtractor.exe'
    shutil.copy2(args.exe, app)
    ui.write_json(out/'passwords.json', dict(Entries=[], LayerEnabled=[True]*4+[False]*4,
                                           LayerEngines=[0]*8, LastPasswords=['']*8,
                                           LastPresetNames=['']*8, UseRamDisk=False,
                                           TempPath=str(out), Parallelism=1))
    with app.open('rb') as stream:
        executable_hash = hashlib.file_digest(stream, 'sha256').hexdigest()
    result = dict(status='running', exe_sha256=executable_hash, checks=[], measurements={})
    process = subprocess.Popen([str(app)], cwd=out, env=dict(os.environ, LOCALAPPDATA=str(out/'localappdata')))
    handle = None
    try:
        hwnd = ui.main_window(process)
        items = ui.controls(hwnd)
        if 127 in items:
            ui.choose_theme(hwnd, 'dark' if args.dark else 'light')
        result['app_theme'] = 'dark' if args.dark else 'light'
        handle = K.OpenProcess(0x400, False, process.pid)
        if not handle:
            raise ctypes.WinError(ctypes.get_last_error())
        thread = U.GetWindowThreadProcessId(hwnd, None)
        controller = K.GetCurrentThreadId()
        attached = U.AttachThreadInput(controller, thread, True)
        if not attached:
            raise ctypes.WinError(ctypes.get_last_error())
        try:
            U.ShowWindow(hwnd, 9)
            U.BringWindowToTop(hwnd)
            U.SetForegroundWindow(hwnd)
            U.SetActiveWindow(hwnd)
            input_edit = ui.controls(hwnd)[100]
            U.SetFocus(input_edit)
            ui.wait(lambda: focus(thread) == input_edit, 'foreground native input edit')
        finally:
            U.AttachThreadInput(controller, thread, False)
        transitions = []
        for _ in range(5):
            previous = focus(thread)
            U.PostMessageW(previous, 0x100, 9, 0)
            current = ui.wait(lambda: focus(thread) if focus(thread) != previous else None, 'Tab moves native focus')
            assert U.IsWindowEnabled(current)
            transitions.append(dict(id=U.GetDlgCtrlID(current), class_name=ui.cls(current)))
        result['measurements']['tab_focus'] = transitions
        result['checks'].append('Tab navigates five enabled native controls')
        if args.toggle_cycles:
            for cycle in range(4):
                ui.choose_theme(hwnd, 'dark' if cycle % 2 == 0 else 'light')
            toggle_before = resources(handle)
            for cycle in range(args.toggle_cycles):
                ui.choose_theme(hwnd, 'dark' if cycle % 2 == 0 else 'light')
            toggle_after = resources(handle)
            result['measurements']['theme_toggles'] = dict(cycles=args.toggle_cycles, before=toggle_before, after=toggle_after)
            assert toggle_after['gdi'] - toggle_before['gdi'] <= 3, result['measurements']['theme_toggles']
            assert toggle_after['user'] - toggle_before['user'] <= 3, result['measurements']['theme_toggles']
            result['checks'].append('Repeated theme switches keep GDI and USER resource counts stable')
        for _ in range(5):
            U.RedrawWindow(hwnd, None, None, 0x185)
        paint_before = resources(handle)
        for _ in range(100):
            U.RedrawWindow(hwnd, None, None, 0x185)
        paint_after = resources(handle)
        result['measurements']['repaint_100'] = dict(before=paint_before, after=paint_after)
        assert paint_after['gdi'] - paint_before['gdi'] <= 3, result['measurements']['repaint_100']
        result['checks'].append('One hundred repaints keep GDI object count stable')
        items = ui.controls(hwnd)
        snapshots = []
        for _ in range(11):
            ui.click(items[120])
            dialog = ui.wait(lambda: ui.named(process.pid, '密码库'), 'open password vault')
            U.PostMessageW(dialog, 0x10, 0, 0)
            ui.wait(lambda: not U.IsWindow(dialog) and U.IsWindowEnabled(hwnd), 'close password vault')
            snapshots.append(resources(handle))
        result['measurements']['vault_open_close_11'] = snapshots
        assert snapshots[-1]['gdi'] - snapshots[0]['gdi'] <= 3, snapshots
        assert snapshots[-1]['user'] - snapshots[0]['user'] <= 3, snapshots
        result['checks'].append('Repeated vault creation and destruction release GDI and USER resources')
        U.PostMessageW(hwnd, 0x10, 0, 0)
        process.wait(timeout=15)
        assert process.returncode == 0
        result['checks'].append('Native process exits cleanly')
        result['status'] = 'passed'
    except BaseException as error:
        result.update(status='failed', error=repr(error))
        raise
    finally:
        if process.poll() is None:
            process.kill()
            process.wait()
        if handle:
            K.CloseHandle(handle)
        result['exit_code'] = process.returncode
        ui.write_json(out/'summary.json', result)
        print(json.dumps(result, ensure_ascii=False), flush=True)


if __name__ == '__main__':
    main()
