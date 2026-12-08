"""Capture native UI states and inspect layout without touching user settings."""
import argparse
import ctypes
import hashlib
import io
import json
import os
import shutil
import struct
import subprocess
import time
import zipfile
import zlib
from ctypes import wintypes as W
from pathlib import Path

import ui_acceptance as ui

U, G = ui.U, ui.G
try:
    U.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))
except AttributeError:
    pass

U.GetParent.argtypes = [W.HWND]
U.GetParent.restype = W.HWND
U.GetClientRect.argtypes = [W.HWND, ctypes.POINTER(ui.Rect)]
U.ClientToScreen.argtypes = [W.HWND, ctypes.POINTER(W.POINT)]
U.GetWindowLongW.argtypes = [W.HWND, ctypes.c_int]
U.GetDC.argtypes = [W.HWND]
U.GetDC.restype = W.HDC
U.DrawTextW.argtypes = [W.HDC, W.LPCWSTR, ctypes.c_int, ctypes.POINTER(ui.Rect), W.UINT]
G.SelectObject.argtypes = [W.HDC, W.HGDIOBJ]
G.SelectObject.restype = W.HGDIOBJ


def sha(path):
    with path.open('rb') as stream:
        return hashlib.file_digest(stream, 'sha256').hexdigest()


def png_from_bmp(source, target):
    raw = source.read_bytes()
    offset = struct.unpack_from('<I', raw, 10)[0]
    width, signed_height, planes, bits = struct.unpack_from('<iiHH', raw, 18)
    assert planes == 1 and bits == 32
    height = abs(signed_height)
    stride = ((width * bits + 31) // 32) * 4
    scanlines = bytearray()
    for row in range(height):
        actual = row if signed_height < 0 else height - row - 1
        line = raw[offset + actual * stride:offset + actual * stride + width * 4]
        rgb = bytearray(width * 3)
        rgb[0::3], rgb[1::3], rgb[2::3] = line[2::4], line[1::4], line[0::4]
        scanlines.append(0)
        scanlines.extend(rgb)
    def chunk(kind, data):
        return struct.pack('>I', len(data)) + kind + data + struct.pack('>I', zlib.crc32(kind + data) & 0xffffffff)
    target.write_bytes(bytes([137,80,78,71,13,10,26,10]) + chunk(b'IHDR', struct.pack('>IIBBBBB', width, height, 8, 2, 0, 0, 0)) + chunk(b'IDAT', zlib.compress(scanlines, 6)) + chunk(b'IEND', b''))
    return dict(width=width, height=height, sha256=sha(target))


def geometry(hwnd):
    frame, client, origin = ui.Rect(), ui.Rect(), W.POINT()
    U.GetWindowRect(hwnd, ctypes.byref(frame))
    U.GetClientRect(hwnd, ctypes.byref(client))
    U.ClientToScreen(hwnd, ctypes.byref(origin))
    entries, clipped = [], []
    for child in ui.children(hwnd):
        if not U.IsWindowVisible(child) or U.GetParent(child) != hwnd:
            continue
        rect = ui.Rect()
        U.GetWindowRect(child, ctypes.byref(rect))
        style = U.GetWindowLongW(child, -16) & 0xffffffff
        name, label = ui.cls(child), ui.text(child)
        row = dict(id=U.GetDlgCtrlID(child), class_name=name, caption=label, style=style, enabled=bool(U.IsWindowEnabled(child)), x=rect.left-origin.x, y=rect.top-origin.y, width=rect.right-rect.left, height=rect.bottom-rect.top)
        row['in_bounds'] = row['x'] >= 0 and row['y'] >= 0 and rect.right <= origin.x + client.right and rect.bottom <= origin.y + client.bottom
        # The icon's HWND text is an accessibility description, not a painted caption.
        if row['id'] == 127:
            row['icon_hit_target'] = row['width'] >= 36 and row['height'] >= 36
            assert row['icon_hit_target'], row
        elif label and (name.casefold() == 'static' or (name.casefold() == 'button' and style & 15 != 7)):
            dc = U.GetDC(child)
            font = U.SendMessageW(child, 0x31, 0, 0)
            old = G.SelectObject(dc, font) if font else None
            allowance = 22 if name.casefold() == 'button' and style & 15 in (2, 3, 5, 6) else 8 if name.casefold() == 'button' else 0
            bounds = ui.Rect(0, 0, max(1, row['width']-allowance), 0)
            try:
                U.DrawTextW(dc, label, -1, ctypes.byref(bounds), 0x400 | 0x10 | 0x800)
            finally:
                if old:
                    G.SelectObject(dc, old)
                U.ReleaseDC(child, dc)
            row['text_height'] = bounds.bottom
            row['text_fits'] = bounds.bottom <= row['height'] + 2
            if not row['text_fits']:
                clipped.append(row)
        entries.append(row)
    interactive = [e for e in entries if e['class_name'].casefold() in ('button', 'edit', 'combobox', 'syslistview32', 'listbox') and not (e['class_name'].casefold() == 'button' and e['style'] & 15 == 7)]
    overlaps = []
    for index, a in enumerate(interactive):
        for b in interactive[index+1:]:
            if min(a['x']+a['width'], b['x']+b['width'])-max(a['x'], b['x']) > 1 and min(a['y']+a['height'], b['y']+b['height'])-max(a['y'], b['y']) > 1:
                overlaps.append([a['id'], b['id']])
    return dict(frame=dict(left=frame.left, top=frame.top, width=frame.right-frame.left, height=frame.bottom-frame.top), client=dict(width=client.right, height=client.bottom), controls=entries, out_of_bounds=[e['id'] for e in entries if not e['in_bounds']], interactive_overlaps=overlaps, clipped_text=clipped)


def dwm_attributes(hwnd):
    dwm = ctypes.WinDLL('dwmapi')
    dwm.DwmGetWindowAttribute.argtypes = [W.HWND, W.DWORD, ctypes.c_void_p, W.DWORD]
    dwm.DwmGetWindowAttribute.restype = ctypes.c_long
    result = {}
    for attribute in (20, 33, 35, 36):
        value = W.DWORD()
        hr = dwm.DwmGetWindowAttribute(hwnd, attribute, ctypes.byref(value), ctypes.sizeof(value))
        result[str(attribute)] = dict(hresult=int(hr), value=value.value)
    return result


def screenshot(hwnd, folder, name):
    U.UpdateWindow(hwnd)
    bmp, png = folder/(name+'.bmp'), folder/(name+'.png')
    ui.screenshot(hwnd, bmp)
    capture = png_from_bmp(bmp, png)
    capture['geometry'] = geometry(hwnd)
    capture['dwm'] = dwm_attributes(hwnd)
    capture['image'] = str(png)
    return capture


def nested_zip(name, data):
    memory = io.BytesIO()
    with zipfile.ZipFile(memory, 'w', compression=zipfile.ZIP_DEFLATED) as bundle:
        bundle.writestr(name, data)
    return memory.getvalue()


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('exe', type=Path)
    parser.add_argument('output', type=Path)
    parser.add_argument('--strict', action='store_true')
    parser.add_argument('--dark', action='store_true')
    parser.add_argument('--dwm', action='store_true')
    args = parser.parse_args()
    source, out = args.exe.resolve(), args.output.resolve()
    out.mkdir(parents=True, exist_ok=False)
    app = out/'FourLayerExtractor.exe'
    shutil.copy2(source, app)
    work, final = out/'临时目录', out/'解压结果'
    work.mkdir()
    source_file = out/'样本 第一层.zip'
    third = nested_zip('说明.txt', '浅色界面验收：第三层独立文件夹。'.encode('utf-8'))
    source_file.write_bytes(nested_zip('第二层.zip', nested_zip('作品合集.zip', third)))
    settings = dict(Entries=[dict(Name='示例密码', Password='example-password')], LastPasswords=['']*8, LastPresetNames=['']*8, LayerEngines=[2]*8, LayerEnabled=[True]*3+[False]*5, UseRamDisk=False, RamDiskSizeMb=4096, TempPath=str(work), Parallelism=2)
    ui.write_json(out/'passwords.json', settings)
    area = ui.Rect()
    U.SystemParametersInfoW(0x30, 0, ctypes.byref(area), 0)
    result = dict(status='running', exe_sha256=sha(app), work_area=[area.left, area.top, area.right, area.bottom], theme='Windows system light/default; no theme mutation', captures={}, checks=[], visual_review='Captured real native windows; inspected geometry and text metrics programmatically, no image-capable model review')
    process = subprocess.Popen([str(app)], cwd=out, env=dict(os.environ, LOCALAPPDATA=str(out/'localappdata')))
    try:
        hwnd = ui.main_window(process)
        items = ui.controls(hwnd)
        if 127 in items:
            ui.choose_theme(hwnd, 'dark' if args.dark else 'light')
        elif args.dark:
            raise AssertionError('Native appearance icon is missing')
        result['app_theme'] = 'dark' if args.dark else 'light'
        ui.set_text(items[100], str(source_file))
        ui.set_text(items[101], str(final))
        ui.set_text(items[102], str(work))
        result['captures']['main-idle'] = screenshot(hwnd, out, 'main-idle')
        ui.click(items[120])
        vault = ui.wait(lambda: ui.named(process.pid, '密码库'), 'vault dialog')
        result['captures']['vault'] = screenshot(vault, out, 'vault')
        U.PostMessageW(vault, 0x10, 0, 0)
        ui.wait(lambda: not U.IsWindow(vault) and U.IsWindowEnabled(hwnd), 'close vault')
        ui.click(items[121])
        ram = ui.wait(lambda: ui.named(process.pid, 'RAM 盘') or ui.named(process.pid, '缺少 ImDisk'), 'RAM dialog or driver notice')
        if ui.is_class(ram, 'FourLayerExtractor.Native.Dialog'):
            result['captures']['ram'] = screenshot(ram, out, 'ram')
            U.PostMessageW(ram, 0x10, 0, 0)
            ui.wait(lambda: not U.IsWindow(ram) and U.IsWindowEnabled(hwnd), 'close RAM dialog')
        else:
            result['captures']['ram-driver-notice'] = screenshot(ram, out, 'ram-driver-notice')
            ui.dismiss(process.pid, '缺少 ImDisk', 7)
        ui.click(items[125])
        expected = final/'作品合集'/'说明.txt'
        ui.wait(lambda: expected.is_file() and U.IsWindowEnabled(items[125]), 'real three-layer extraction', seconds=60)
        assert expected.read_text(encoding='utf-8') == '浅色界面验收：第三层独立文件夹。'
        result['checks'].append('Real three-layer extraction succeeds into third-archive folder')
        result['captures']['main-complete'] = screenshot(hwnd, out, 'main-complete')
        for name, capture in result['captures'].items():
            layout = capture['geometry']
            assert not layout['out_of_bounds'], (name, 'out of bounds', layout['out_of_bounds'])
            assert not layout['interactive_overlaps'], (name, 'interactive overlaps', layout['interactive_overlaps'])
            if args.strict:
                assert not layout['clipped_text'], (name, 'clipped text', layout['clipped_text'])
            if args.dwm and name != 'ram-driver-notice':
                assert capture['dwm']['20']['hresult'] == 0 and capture['dwm']['20']['value'] == int(args.dark), (name, 'DWM dark title', capture['dwm'])
                assert capture['dwm']['33']['hresult'] == 0 and capture['dwm']['33']['value'] == 2, (name, 'DWM rounded corner preference', capture['dwm'])
        result['checks'].append('All captured controls are in bounds with no interactive overlap')
        if args.strict:
            result['checks'].append('All captured static and button captions fit their allocated height')
        if args.dwm:
            result['checks'].append('Native main and app-dialog DWM dark title flags match palette and rounded preference is applied')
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
        result['exit_code'] = process.returncode
        result['check_count'] = len(result['checks'])
        ui.write_json(out/'summary.json', result)
        print(json.dumps(dict(status=result['status'], checks=result['check_count'], output=str(out), captures=list(result['captures'])), ensure_ascii=False), flush=True)


if __name__ == '__main__':
    main()
