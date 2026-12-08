"""Lead acceptance of real native appearance menus; never changes Windows settings."""
import argparse
import ctypes as C
import json
import os
import shutil
import subprocess
import time
import winreg
from ctypes import wintypes as W
from pathlib import Path
from PIL import ImageGrab
import ui_acceptance as ui
import ui_visual_acceptance as visual
import ui_resource_acceptance as resource

U = ui.U
U.GetMenuItemCount.argtypes = [W.HMENU]
U.GetMenuItemID.argtypes = [W.HMENU, C.c_int]
U.GetMenuItemID.restype = W.UINT
U.GetMenuState.argtypes = [W.HMENU, W.UINT, W.UINT]
U.GetMenuState.restype = W.UINT
U.GetMenuStringW.argtypes = [W.HMENU, W.UINT, W.LPWSTR, C.c_int, W.UINT]
U.keybd_event.argtypes = [W.BYTE, W.BYTE, W.DWORD, C.c_size_t]
U.mouse_event.argtypes = [W.DWORD, W.DWORD, W.DWORD, W.DWORD, C.c_size_t]
U.SetCursorPos.argtypes = [C.c_int, C.c_int]
U.SetActiveWindow.argtypes = [W.HWND]
U.SetActiveWindow.restype = W.HWND


def system_value():
    try:
        with winreg.OpenKey(winreg.HKEY_CURRENT_USER, r'SoftwareMicrosoftWindowsCurrentVersionThemesPersonalize') as key:
            return winreg.QueryValueEx(key, 'AppsUseLightTheme')[0]
    except OSError:
        return 1


def key(code):
    flags = 1 if code in (0x26, 0x28) else 0
    U.keybd_event(code, 0, flags, 0)
    U.keybd_event(code, 0, flags | 2, 0)
    time.sleep(.04)


def focus_control(main, control):
    thread = U.GetWindowThreadProcessId(main, None)
    controller = resource.K.GetCurrentThreadId()
    assert U.AttachThreadInput(controller, thread, True)
    try:
        U.SetForegroundWindow(main)
        U.SetActiveWindow(main)
        U.SetFocus(control)
        ui.wait(lambda: resource.focus(thread) == control, 'prepare native control focus')
    finally:
        U.AttachThreadInput(controller, thread, False)
    return thread


def popup(pid):
    return next((h for h in ui.windows(pid) if ui.cls(h) == '#32768'), None)


def menu_items(menu_window):
    handle = U.SendMessageW(menu_window, 0x1E1, 0, 0)
    assert U.GetMenuItemCount(handle) == 3
    items = []
    for index in range(3):
        command = U.GetMenuItemID(handle, index)
        label = C.create_unicode_buffer(100)
        U.GetMenuStringW(handle, command, label, len(label), 0)
        items.append(dict(id=command, label=label.value, checked=bool(U.GetMenuState(handle, command, 0) & 8)))
    assert [i['id'] for i in items] == [128, 129, 130]
    assert [i['label'] for i in items] == ['跟随 Windows', '浅色', '深色']
    return handle, items


def open_menu(process, main, method='mouse'):
    control = ui.controls(main)[127]
    focus_control(main, control)
    if method == 'mouse':
        rect = ui.Rect()
        U.GetWindowRect(control, C.byref(rect))
        U.SetCursorPos((rect.left + rect.right)//2, (rect.top + rect.bottom)//2)
        U.mouse_event(2, 0, 0, 0, 0)
        U.mouse_event(4, 0, 0, 0, 0)
    else:
        key(0x20 if method == 'space' else 0x0D)
    return ui.wait(lambda: popup(process.pid), 'real appearance menu ' + method)


def cancel_menu(process):
    key(0x1B)
    ui.wait(lambda: not popup(process.pid), 'Esc cancels native menu')


def select(process, main, command):
    handle, items = menu_items(open_menu(process, main))
    for _ in range(4):
        if U.GetMenuState(handle, command, 0) & 128:
            break
        key(0x28)
    assert U.GetMenuState(handle, command, 0) & 128
    key(0x0D)
    ui.wait(lambda: not popup(process.pid), 'native menu selection completes')
    mode = {128:'跟随 Windows', 129:'外观：浅色', 130:'外观：深色'}[command]
    ui.wait(lambda: mode in ui.text(ui.controls(main)[127]), 'native menu applies preference')
    return items


def state(main):
    items = ui.controls(main)
    return dict(texts={str(i):ui.text(items[i]) for i in [100,101,102,*range(240,248)]},
                engines=[U.SendMessageW(items[i],0x147,0,0) for i in range(220,228)],
                layers=[U.SendMessageW(items[i],0xF0,0,0) for i in range(200,208)],
                parallel=U.SendMessageW(items[124],0x147,0,0), delete=U.SendMessageW(items[123],0xF0,0,0))


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('exe',type=Path)
    parser.add_argument('output',type=Path)
    args=parser.parse_args()
    out=args.output.resolve()
    out.mkdir(parents=True,exist_ok=False)
    app=out/'FourLayerExtractor.exe'
    shutil.copy2(args.exe,app)
    ui.write_json(out/'passwords.json',dict(Entries=[],LastPasswords=['fixture-value']*8,LastPresetNames=['']*8,
                                         LayerEnabled=[True]*4+[False]*4,LayerEngines=[0]*8,TempPath=str(out),UseRamDisk=False,Parallelism=2))
    result=dict(status='running',exe_sha256=visual.sha(app),checks=[],system_value_before=system_value(),captures={})
    process=subprocess.Popen([str(app)],cwd=out,env=dict(os.environ,LOCALAPPDATA=str(out/'localappdata')))
    try:
        main=ui.main_window(process)
        ui.wait(lambda: 247 in ui.controls(main), 'controls initialized')
        items=ui.controls(main)
        icon=items[127]
        assert '跟随 Windows' in ui.text(icon) and '点击选择主题' in ui.text(icon)
        attrs=visual.dwm_attributes(main)
        assert attrs['20']['value'] == int(system_value()==0) and attrs['33']['value']==2
        result['default_dwm']=attrs
        geometry=visual.geometry(main)
        result['icon_geometry']=next(c for c in geometry['controls'] if c['id']==127)
        assert result['icon_geometry']['icon_hit_target']
        result['checks'].append('Default preference follows read-only AppsUseLightTheme and matches DWM title bar')
        for method in ['mouse','space','enter']:
            handle, entries=menu_items(open_menu(process,main,method))
            assert [i['checked'] for i in entries]==[True,False,False]
            result['menu_'+method]=entries
            if method=='mouse':
                rect=ui.Rect(); U.GetWindowRect(main,C.byref(rect))
                ImageGrab.grab(bbox=(rect.left,rect.top,rect.right,rect.bottom),all_screens=True).save(out/'appearance-menu.png')
            cancel_menu(process)
        result['checks'].append('Real mouse click, Space and Enter open the checked three-item menu; Esc cancels')
        for command, dark in [(129,False),(130,True)]:
            select(process,main,command)
            handle, entries=menu_items(open_menu(process,main))
            assert [i['checked'] for i in entries]==[False,not dark,dark]
            cancel_menu(process)
            setting=C.create_unicode_buffer('ImmersiveColorSet')
            U.SendMessageW(main,0x1A,0,C.addressof(setting)); U.SendMessageW(main,0x31A,0,0)
            assert '跟随 Windows' not in ui.text(icon)
            attrs=visual.dwm_attributes(main)
            assert attrs['20']['value']==int(dark)
            mode='dark' if dark else 'light'
            result['captures'][mode]=visual.screenshot(main,out,'main-'+mode)
        result['checks'].append('Real keyboard menu selection works and manual light/dark survives system notifications')
        ui.set_text(items[100],'D:/fixture/input😀.zip'); ui.set_text(items[101],'D:/fixture/output😀')
        U.SendMessageW(items[220],0x14E,2,0)
        before=state(main)
        thread=focus_control(main,items[101]); U.SendMessageW(items[101],0xB1,2,5)
        selection=U.SendMessageW(items[101],0xB0,0,0)
        ui.choose_theme(main,'light'); ui.choose_theme(main,'dark')
        assert state(main)==before and resource.focus(thread)==items[101] and U.SendMessageW(items[101],0xB0,0,0)==selection
        result['checks'].append('Theme round trip preserves inputs, layers, selectors, checkbox, focus and caret selection')
        select(process,main,128)
        U.SendMessageW(main,0x1A,0,C.addressof(setting)); U.SendMessageW(main,0x31A,0,0)
        assert '跟随 Windows' in ui.text(icon) and visual.dwm_attributes(main)['20']['value']==int(system_value()==0)
        result['checks'].append('Follow mode handles setting/theme messages and refreshes the effective appearance')
        U.PostMessageW(main,0x10,0,0); process.wait(timeout=15)
        assert process.returncode==0
        result['checks'].append('Native process exits cleanly')
        result['system_value_after']=system_value()
        assert result['system_value_before']==result['system_value_after']
        result['limitations']=['Windows global theme was not changed; opposite registry values and high contrast are covered by resolver unit tests only.']
        result['status']='passed'
    except BaseException as error:
        result.update(status='failed',error=repr(error))
        raise
    finally:
        if process.poll() is None: process.kill(); process.wait()
        result['exit_code']=process.returncode
        ui.write_json(out/'summary.json',result)
        print(json.dumps(dict(status=result['status'],checks=len(result['checks']),output=str(out),error=result.get('error')),ensure_ascii=False),flush=True)


if __name__=='__main__':
    main()
