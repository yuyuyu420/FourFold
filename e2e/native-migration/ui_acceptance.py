"""Win32 acceptance against an isolated copy of the existing native release build."""
import ctypes
import hashlib
import io
import json
import os
import shutil
import subprocess
import sys
import time
import zipfile
from ctypes import wintypes as W
from datetime import datetime
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
NATIVE_EXE = ROOT / 'FourLayerExtractor.Native/target/x86_64-pc-windows-gnullvm/release/FourLayerExtractor.exe'
DIST_EXE = ROOT / 'dist/native/FourLayerExtractor.exe'
U = ctypes.WinDLL('user32', use_last_error=True)
G = ctypes.WinDLL('gdi32', use_last_error=True)
CB = ctypes.WINFUNCTYPE(W.BOOL, W.HWND, W.LPARAM)
U.EnumWindows.argtypes = [CB, W.LPARAM]
U.EnumChildWindows.argtypes = [W.HWND, CB, W.LPARAM]
U.GetWindowThreadProcessId.argtypes = [W.HWND, ctypes.POINTER(W.DWORD)]
U.GetDlgCtrlID.argtypes = [W.HWND]
U.GetDlgCtrlID.restype = ctypes.c_int
U.GetWindowTextW.argtypes = [W.HWND, W.LPWSTR, ctypes.c_int]
U.GetClassNameW.argtypes = [W.HWND, W.LPWSTR, ctypes.c_int]
U.IsWindow.argtypes = [W.HWND]
U.IsWindowVisible.argtypes = [W.HWND]
U.IsWindowEnabled.argtypes = [W.HWND]
U.PostMessageW.argtypes = [W.HWND, W.UINT, W.WPARAM, W.LPARAM]
U.SendMessageW.argtypes = [W.HWND, W.UINT, W.WPARAM, W.LPARAM]
U.SendMessageW.restype = ctypes.c_ssize_t
U.SetWindowTextW.argtypes = [W.HWND, W.LPCWSTR]


class Rect(ctypes.Structure):
    _fields_ = [('left', W.LONG), ('top', W.LONG), ('right', W.LONG), ('bottom', W.LONG)]


U.GetWindowRect.argtypes = [W.HWND, ctypes.POINTER(Rect)]


def text(hwnd):
    buffer = ctypes.create_unicode_buffer(20000)
    U.GetWindowTextW(hwnd, buffer, len(buffer))
    return buffer.value


def cls(hwnd):
    buffer = ctypes.create_unicode_buffer(256)
    U.GetClassNameW(hwnd, buffer, len(buffer))
    return buffer.value


def set_text(hwnd, value):
    buffer = ctypes.create_unicode_buffer(value)
    if not U.SendMessageW(hwnd, 0xC, 0, ctypes.cast(buffer, ctypes.c_void_p).value):
        raise ctypes.WinError(ctypes.get_last_error())


def is_class(hwnd, class_name):
    # MessageBox uses BUTTON here; common file dialogs can return Button.
    return cls(hwnd).casefold() == class_name.casefold()


def windows(pid):
    result = []

    @CB
    def visit(hwnd, _):
        owner = W.DWORD()
        U.GetWindowThreadProcessId(hwnd, ctypes.byref(owner))
        if owner.value == pid and U.IsWindowVisible(hwnd):
            result.append(hwnd)
        return True

    U.EnumWindows(visit, 0)
    return result


def children(hwnd):
    result = []

    @CB
    def visit(child, _):
        result.append(child)
        return True

    U.EnumChildWindows(hwnd, visit, 0)
    return result


def controls(hwnd):
    return {U.GetDlgCtrlID(child): child for child in children(hwnd)}


def wait(predicate, description, seconds=12):
    end = time.monotonic() + seconds
    while time.monotonic() < end:
        value = predicate()
        if value:
            return value
        time.sleep(.03)
    raise TimeoutError(description)


def click(hwnd):
    if not U.PostMessageW(hwnd, 0xF5, 0, 0):  # BM_CLICK
        raise ctypes.WinError(ctypes.get_last_error())


def named(pid, title):
    return next((hwnd for hwnd in windows(pid) if text(hwnd) == title), None)


def button(hwnd, control_id):
    return next((child for child in children(hwnd) if U.GetDlgCtrlID(child) == control_id
                 and is_class(child, 'button') and U.IsWindowVisible(child)), None)


def confirmation_button(hwnd):
    candidates = [child for child in children(hwnd) if is_class(child, 'button')
                  and U.IsWindowVisible(child) and U.IsWindowEnabled(child)]
    return candidates[0] if len(candidates) == 1 else None


def dismiss(pid, title, control_id=None):
    hwnd = wait(lambda: named(pid, title), 'notice ' + title)
    print('INFO: notice ' + title + ' ' + json.dumps(control_snapshot(hwnd)), flush=True)
    click(wait(lambda: confirmation_button(hwnd) if control_id is None else button(hwnd, control_id),
               'notice button ' + title))
    wait(lambda: not U.IsWindow(hwnd), 'close notice ' + title)


def main_window(process):
    return wait(lambda: next((hwnd for hwnd in windows(process.pid)
                             if is_class(hwnd, 'FourLayerExtractor.Native.Main')), None),
                'native main window')


def write_json(path, value):
    path.write_text(json.dumps(value, ensure_ascii=False, indent=2), encoding='utf-8')


def control_snapshot(hwnd):
    return [dict(id=U.GetDlgCtrlID(child), class_name=cls(child),
                 visible=bool(U.IsWindowVisible(child)), enabled=bool(U.IsWindowEnabled(child)))
            for child in children(hwnd)]


def screenshot(hwnd, path):
    from struct import pack
    rect = Rect()
    U.GetWindowRect(hwnd, ctypes.byref(rect))
    width, height = rect.right - rect.left, rect.bottom - rect.top
    U.GetWindowDC.argtypes = [W.HWND]
    U.GetWindowDC.restype = W.HDC
    U.ReleaseDC.argtypes = [W.HWND, W.HDC]
    G.CreateCompatibleDC.argtypes = [W.HDC]
    G.CreateCompatibleDC.restype = W.HDC
    G.CreateCompatibleBitmap.argtypes = [W.HDC, ctypes.c_int, ctypes.c_int]
    G.CreateCompatibleBitmap.restype = W.HBITMAP
    G.SelectObject.argtypes = [W.HDC, W.HGDIOBJ]
    G.SelectObject.restype = W.HGDIOBJ
    G.DeleteObject.argtypes = [W.HGDIOBJ]
    G.DeleteDC.argtypes = [W.HDC]
    U.PrintWindow.argtypes = [W.HWND, W.HDC, W.UINT]

    class Header(ctypes.Structure):
        _fields_ = [('size', W.DWORD), ('width', W.LONG), ('height', W.LONG), ('planes', W.WORD),
                    ('bits', W.WORD), ('compression', W.DWORD), ('image_size', W.DWORD),
                    ('x', W.LONG), ('y', W.LONG), ('colors', W.DWORD), ('important', W.DWORD)]

    dc = U.GetWindowDC(hwnd)
    memory = G.CreateCompatibleDC(dc)
    bitmap = G.CreateCompatibleBitmap(dc, width, height)
    old = G.SelectObject(memory, bitmap)
    try:
        if not U.PrintWindow(hwnd, memory, 2):
            raise ctypes.WinError(ctypes.get_last_error())
        header = Header(40, width, -height, 1, 32, 0, width * height * 4, 0, 0, 0, 0)
        data = ctypes.create_string_buffer(width * height * 4)
        G.GetDIBits.argtypes = [W.HDC, W.HBITMAP, W.UINT, W.UINT, ctypes.c_void_p,
                               ctypes.POINTER(Header), W.UINT]
        if not G.GetDIBits(memory, bitmap, 0, height, data, ctypes.byref(header), 0):
            raise ctypes.WinError(ctypes.get_last_error())
        path.write_bytes(pack('<2sIHHI', b'BM', 54 + len(data), 0, 0, 54) + bytes(header) + data.raw)
    finally:
        G.SelectObject(memory, old)
        G.DeleteObject(bitmap)
        G.DeleteDC(memory)
        U.ReleaseDC(hwnd, dc)


def export_report(process, hwnd, path, out, check):
    click(controls(hwnd)[126])
    picker = wait(lambda: named(process.pid, '导出诊断日志'), 'native log save dialog')
    check(is_class(picker, '#32770'), 'export opens native save dialog')
    edit = wait(lambda: next((child for child in reversed(children(picker))
                             if is_class(child, 'edit') and U.IsWindowVisible(child)), None),
                'file name edit')
    set_text(edit, str(path))
    click(wait(lambda: button(picker, 1), 'native save button'))
    wait(path.exists, 'exported log created')
    notice = wait(lambda: named(process.pid, '导出日志'), 'export success notice')
    snapshot = control_snapshot(notice)
    write_json(out / 'export-notice-controls.json', snapshot)
    print('INFO: export notice controls ' + json.dumps(snapshot), flush=True)
    click(wait(lambda: confirmation_button(notice), 'export confirmation button'))
    wait(lambda: not U.IsWindow(notice) and U.IsWindowEnabled(hwnd), 'success returns to main')
    return path.read_bytes()


def set_layer(hwnd, layer, enabled):
    control = controls(hwnd)[200 + layer]
    if bool(U.SendMessageW(control, 0xF0, 0, 0)) != enabled:  # BM_GETCHECK
        click(control)
        wait(lambda: bool(U.SendMessageW(control, 0xF0, 0, 0)) == enabled, 'layer checkbox')


def choose_theme(hwnd, mode):
    choices = {'system': (128, '跟随'), 'light': (129, '浅色'), 'dark': (130, '深色')}
    command, label = choices[mode]
    theme = controls(hwnd).get(127)
    if not theme:
        raise AssertionError('Native appearance icon is missing')
    U.PostMessageW(hwnd, 0x111, command, 0)
    wait(lambda: label in text(theme) and (mode == 'system' or '跟随' not in text(theme)), 'appearance preference ' + mode)


def main():
    exe = Path(sys.argv[1]).resolve()
    dark_mode = '--dark' in sys.argv[2:]
    exercise_theme = '--exercise-theme' in sys.argv[2:]
    if exe not in {NATIVE_EXE.resolve(), DIST_EXE.resolve()}:
        raise ValueError('GUI acceptance requires the existing native target or matching dist/native executable')
    if hashlib.sha256(exe.read_bytes()).digest() != hashlib.sha256(NATIVE_EXE.read_bytes()).digest():
        raise ValueError('native executable differs from the current target release build')
    out = ROOT / 'e2e/native-migration/ui-results' / datetime.now().strftime('%Y%m%d-%H%M%S-%f')
    out.mkdir(parents=True)
    print('RESULTS: ' + str(out), flush=True)
    isolated = out / 'FourLayerExtractor.exe'
    shutil.copy2(exe, isolated)
    source_hash = hashlib.sha256(exe.read_bytes()).hexdigest()
    if hashlib.sha256(isolated.read_bytes()).hexdigest() != source_hash:
        raise AssertionError('isolated executable hash differs from source')
    checks, processes = [], []
    environment = dict(os.environ, LOCALAPPDATA=str(out / 'localappdata'))
    summary = dict(status='running', executable=str(exe), isolated=str(isolated), sha256=source_hash,
                   checks=checks, pids=[], excluded_pid=23872)

    def check(value, label):
        if not value:
            raise AssertionError(label)
        checks.append(label)
        print('PASS: ' + label, flush=True)

    def launch(path=isolated):
        process = subprocess.Popen([str(path)], cwd=path.parent, env=environment)
        processes.append(process)
        summary['pids'].append(process.pid)
        check(process.pid != 23872, 'acceptance owns a separate native process')
        if path == isolated:
            main = main_window(process)
            theme = controls(main).get(127)
            check(bool(theme), 'appearance icon available')
            choose_theme(main, 'dark' if dark_mode else 'light')
        summary['app_theme'] = 'dark' if dark_mode else 'light'
        return process

    secret = 'native-ui-secret-fixture-not-for-export'
    unicode_secret = '口令🔒é密碼-独立验收'
    added_secret = 'vault-added-密碼🔒-fixture'
    settings = dict(Entries=[dict(Name='测试密码条目', Password=secret),
                             dict(Name='Unicode 😀', Password=unicode_secret)],
                    LastPasswords=[secret, unicode_secret] + [secret] * 6,
                    LastPresetNames=[''] * 8, LayerEngines=[0] * 8,
                    LayerEnabled=[True] * 4 + [False] * 4, UseRamDisk=False,
                    RamDiskSizeMb=4096, TempPath=str(out), Parallelism=1)
    vault_path = out / 'passwords.json'
    write_json(vault_path, settings)
    try:
        process = launch()
        hwnd = main_window(process)
        items = controls(hwnd)
        required = [100, 101, 102, 110, 111, 112, 120, 121, 122, 123, 124, 125, 126]
        required += list(range(200, 208)) + list(range(220, 228)) + list(range(240, 248))
        for item in required:
            check(item in items, 'control ' + str(item) + ' exists')
        check(U.IsWindowEnabled(items[126]), 'log export available while idle')
        check(U.SendMessageW(items[124], 0x146, 0, 0) == 4, 'four concurrency choices')
        check(all(U.SendMessageW(items[index], 0x146, 0, 0) == 4 for index in range(220, 228)),
              'all eight engine selectors have four options')
        check(all(bool(U.IsWindowEnabled(items[220 + index])) == (index < 4)
                  and bool(U.IsWindowEnabled(items[240 + index])) == (index < 4) for index in range(8)),
              'disabled layers disable both engine and password controls')
        frame, geometry = Rect(), []
        U.GetWindowRect(hwnd, ctypes.byref(frame))
        for item in [100, 101, 102, 120, 121, 125, 126] + list(range(200, 208)) + list(range(220, 228)) + list(range(240, 248)):
            rect = Rect()
            U.GetWindowRect(items[item], ctypes.byref(rect))
            geometry.append(dict(id=item, left=rect.left, top=rect.top, right=rect.right, bottom=rect.bottom))
            check(rect.left >= frame.left and rect.right <= frame.right and rect.top >= frame.top and rect.bottom <= frame.bottom,
                  'control ' + str(item) + ' in window bounds')
        write_json(out / 'geometry.json', geometry)
        screenshot(hwnd, out / 'main-window-after.bmp')
        set_layer(hwnd, 4, True)
        wait(lambda: U.IsWindowEnabled(items[224]) and U.IsWindowEnabled(items[244]), 'enable fifth layer')
        check(True, 'enabling a layer enables its selectors')
        U.SendMessageW(items[224], 0x14E, 3, 0)  # CB_SETCURSEL
        U.SendMessageW(items[124], 0x14E, 3, 0)
        set_text(items[247], unicode_secret)

        click(items[120])
        dialog = wait(lambda: named(process.pid, '密码库'), 'password vault dialog')
        editor = controls(dialog)
        check(all(index in editor for index in range(301, 308)), 'vault retains list, editors, visibility and CRUD controls')
        check(U.SendMessageW(editor[301], 0x18B, 0, 0) == 2, 'legacy vault entries populate the list')
        U.SendMessageW(editor[305], 0xF5, 0, 0)  # Complete New before filling its editors.
        set_text(editor[302], '新增条目 😀')
        set_text(editor[303], added_secret)
        check(U.SendMessageW(editor[303], 0xD2, 0, 0) != 0, 'vault password starts masked')
        click(editor[304])
        wait(lambda: U.SendMessageW(editor[303], 0xD2, 0, 0) == 0, 'show vault password')
        click(editor[304])
        wait(lambda: U.SendMessageW(editor[303], 0xD2, 0, 0) != 0, 'mask vault password again')
        check(True, 'vault password visibility toggle works')
        click(editor[306])
        wait(lambda: U.SendMessageW(editor[301], 0x18B, 0, 0) == 3, 'new Unicode vault entry')
        U.PostMessageW(dialog, 0x10, 0, 0)
        wait(lambda: not U.IsWindow(dialog) and U.IsWindowEnabled(hwnd), 'close vault dialog')
        check(True, 'vault saves Unicode entry and returns to main')

        click(items[121])
        ram = wait(lambda: named(process.pid, 'RAM 盘') or named(process.pid, '缺少 ImDisk'), 'RAM management window')
        if is_class(ram, 'FourLayerExtractor.Native.Dialog'):
            ram_items = controls(ram)
            check(all(index in ram_items for index in [2, 401, 402, 403, 404, 405]), 'RAM dialog retains size, drive and management controls')
            check(U.IsWindowEnabled(ram_items[403]) and not U.IsWindowEnabled(ram_items[404]), 'RAM dialog has no owned drive before any creation')
            U.PostMessageW(ram, 0x10, 0, 0)
            wait(lambda: not U.IsWindow(ram) and U.IsWindowEnabled(hwnd), 'close RAM dialog')
        else:
            dismiss(process.pid, '缺少 ImDisk', 7)  # IDNO; do not open or install anything.
            check(True, 'missing ImDisk offers a separately installed driver')
        check(not U.SendMessageW(items[122], 0xF0, 0, 0), 'RAM inspection does not enable or create a drive')

        # Trigger an actual product error containing known secrets, rather than merely checking omitted fields.
        set_text(items[100], str(out / ('missing-' + secret + '-' + unicode_secret + '.zip')))
        click(items[125])
        notice = wait(lambda: named(process.pid, '开始解压'), 'invalid input error')
        error_text = '\n'.join(text(child) for child in children(notice))
        check(secret not in error_text and unicode_secret not in error_text and '[密码已省略]' in error_text,
              'visible errors redact ASCII and Unicode passwords')
        dismiss(process.pid, '开始解压')
        click(items[126])
        picker = wait(lambda: named(process.pid, '导出诊断日志'), 'cancel save dialog')
        U.PostMessageW(picker, 0x10, 0, 0)
        wait(lambda: not U.IsWindow(picker) and U.IsWindowEnabled(hwnd), 'cancel save returns to main')
        check(not list(out.glob('*.txt')), 'cancel produces no log file')
        raw = export_report(process, hwnd, out / '用户日志.txt', out, check)
        body = raw.decode('utf-8-sig')
        check(raw.startswith(b'\xef\xbb\xbf') and not raw[3:].startswith(b'\xef\xbb\xbf'), 'export uses exactly one UTF8 BOM')
        check(all(value not in body for value in [secret, unicode_secret, added_secret]), 'ASCII and Unicode passwords absent from exported report')
        check('[密码已省略]' in body, 'export redacts passwords occurring in paths and error logs')
        check(all(value in body for value in ['程序版本：', '构建标识：', '操作系统：', 'Rust / Win32 native', '系统架构：', '程序路径：', '密码库保存位置：']),
              'export identifies native build, environment and paths')
        check(all('第 ' + str(index) + ' 层：' in body for index in range(1, 9)), 'export includes all eight layer states')
        check('=== 任务列表 ===' in body and '=== 运行日志' in body and '外层文件不存在' in body, 'export includes task context and real error logs')
        U.PostMessageW(hwnd, 0x10, 0, 0)
        process.wait(timeout=10)
        check(process.returncode == 0, 'idle close exits cleanly')
        saved = json.loads(vault_path.read_text(encoding='utf-8-sig'))
        check(saved['Entries'][0]['Password'] == secret and any(entry['Password'] == added_secret for entry in saved['Entries']),
              'legacy PascalCase vault and new Unicode entry survive round trip')
        check(saved['LastPasswords'][7] == unicode_secret and saved['LayerEngines'][4] == 3 and saved['LayerEnabled'][4] and saved['Parallelism'] == 4,
              'all eight layers and selected concurrency persist')
        check(not any('_' in key or key[0].islower() for key in saved), 'saved vault uses PascalCase keys only')
        check(not list(out.glob('.passwords-*.tmp')), 'atomic vault saves leave no staging file')

        # Four real layers retain the third archive's name after a differently named fourth layer.
        # Closing during a worker run must still wait for extraction and per-task cleanup.
        work, output = out / '临时 工作', out / '最终 输出'
        work.mkdir()
        archive = out / '关闭时解压 第一层.zip'
        payload = ('原生关闭验收 😀\r\n' * 16384).encode('utf-8')
        fourth = io.BytesIO()
        with zipfile.ZipFile(fourth, 'w', compression=zipfile.ZIP_DEFLATED) as bundle:
            bundle.writestr('验收 内容.txt', payload)
            bundle.writestr('large.bin', b'0123456789abcdef' * (4 * 1024 * 1024))

        def nested_zip(name, content):
            memory = io.BytesIO()
            with zipfile.ZipFile(memory, 'w', compression=zipfile.ZIP_DEFLATED) as bundle:
                bundle.writestr(name, content)
            return memory.getvalue()

        third_name = '第三层 归档😀.zip'
        third = nested_zip('第四层 不同名字.zip', fourth.getvalue())
        second = nested_zip(third_name, third)
        archive.write_bytes(nested_zip('第二层 不同名字.zip', second))
        process = launch()
        hwnd = main_window(process)
        items = controls(hwnd)
        for index in range(8):
            set_layer(hwnd, index, index < 4)
            if index < 4:
                U.SendMessageW(items[220 + index], 0x14E, 2, 0)  # 7-Zip for each of four layers.
        set_text(items[100], str(archive))
        set_text(items[101], str(output))
        set_text(items[102], str(work))
        click(items[125])
        wait(lambda: not U.IsWindowEnabled(items[125]), 'batch worker starts')
        check(not U.IsWindowEnabled(items[100]) and U.IsWindowEnabled(items[126]), 'worker locks mutable controls while export remains available')
        if exercise_theme:
            check(U.IsWindowEnabled(items[127]), 'theme switch remains usable during extraction')
            choose_theme(hwnd, 'light' if dark_mode else 'dark')
            check(True, 'live theme switch preserves active extraction and close workflow')
        U.SendMessageW(hwnd, 0x10, 0, 0)
        summary['close_while_running_observed'] = any('正在等待工作线程结束' in text(child) for child in children(hwnd)) if U.IsWindow(hwnd) else False
        process.wait(timeout=45)
        check(process.returncode == 0, 'close during extraction exits cleanly after worker finishes')
        final_folder = output / Path(third_name).stem
        check(final_folder.is_dir() and list(output.iterdir()) == [final_folder],
              'final output is one new folder named after the third archive')
        check((final_folder / '验收 内容.txt').read_bytes() == payload and (final_folder / 'large.bin').stat().st_size == 64 * 1024 * 1024,
              'close during extraction preserves complete Unicode output')
        check(sorted(path.name for path in final_folder.iterdir()) == ['large.bin', '验收 内容.txt'],
              'fourth-layer content stays inside the third-layer folder without outer wrappers')
        summary['third_layer_folder'] = str(final_folder)
        summary['third_layer_archive'] = third_name
        check(archive.is_file(), 'original archive is retained when deletion is unchecked')
        leftovers = [path.name for path in work.iterdir() if path.name != '.FourLayerExtractor-engine']
        check(not leftovers, 'close during extraction leaves no task or engine staging directory')
        shutil.rmtree(output)
        shutil.rmtree(work)
        check(True, 'worker releases handles before process exit and cleanup')

        # A malformed vault must survive startup and closing byte-for-byte.
        bad = out / 'malformed-vault'
        bad.mkdir()
        bad_exe = bad / 'FourLayerExtractor.exe'
        shutil.copy2(isolated, bad_exe)
        bad_bytes = b'{broken-vault'
        (bad / 'passwords.json').write_bytes(bad_bytes)
        process = launch(bad_exe)
        hwnd = main_window(process)
        dismiss(process.pid, '密码库提示')
        U.PostMessageW(hwnd, 0x10, 0, 0)
        process.wait(timeout=10)
        check(process.returncode == 0 and (bad / 'passwords.json').read_bytes() == bad_bytes,
              'malformed vault remains unchanged through startup warning and close')
        summary['status'] = 'passed'
    except BaseException as error:
        summary.update(status='failed', error=repr(error))
        raise
    finally:
        for process in processes:
            if process.poll() is None:
                # Only handles created by launch(); never enumerate or stop another application.
                process.kill()
                process.wait()
        summary['count'] = len(checks)
        summary['exit_codes'] = [process.returncode for process in processes]
        write_json(out / 'summary.json', summary)
        print('SUMMARY: ' + summary['status'] + ', ' + str(len(checks)) + ' checks; ' + str(out), flush=True)


if __name__ == '__main__':
    main()
