"""Reproduce distinct 7-Zip exit-2 causes in an isolated released GUI."""
import ctypes
import hashlib
import json
import os
import shutil
import subprocess
import sys
import zipfile
from datetime import datetime
from pathlib import Path

TASK = Path(__file__).resolve().parent
ROOT = TASK.parents[1]
sys.path.insert(0, str(TASK))
import ui_acceptance as ui


def main():
    out = TASK / 'sevenzip-error2-investigation' / datetime.now().strftime('%Y%m%d-%H%M%S')
    out.mkdir(parents=True)
    source = Path(sys.argv[1]).resolve() if len(sys.argv) > 1 else ui.NATIVE_EXE
    app = out / 'FourLayerExtractor.exe'
    shutil.copy2(source, app)
    engine = out / 'fixture-engine'
    engine.mkdir()
    with zipfile.ZipFile(ROOT / 'FourLayerExtractor/vendor/peazip_portable-11.4.0.WIN64.zip') as bundle:
        for name in ('7z.exe', '7z.dll'):
            archived = next(n for n in bundle.namelist() if n.endswith('/res/bin/7z/' + name))
            (engine / name).write_bytes(bundle.read(archived))
    data = out / 'fixture-data'
    data.mkdir()
    payload = '加密解压验收 Unicode 内容'.encode('utf-8')
    (data / 'marker.txt').write_bytes(payload)
    correct = 'fixture-密码 空格🔒'
    wrong = 'fixture-wrong-password'
    encrypted = out / 'encrypted.7z'
    generated = subprocess.run([str(engine / '7z.exe'), 'a', '-t7z', '-mhe=on', '-p' + correct,
                                str(encrypted), 'marker.txt'], cwd=data, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    assert generated.returncode == 0
    broken = out / 'invalid.7z'
    broken.write_bytes(b'fixture deliberately invalid archive, not encrypted data')
    temp = out / 'temp'
    temp.mkdir()
    ui.write_json(out / 'passwords.json', dict(Entries=[], LayerEnabled=[True]+[False]*7,
                  LayerEngines=[2]*8, LastPasswords=['']*8, LastPresetNames=['']*8,
                  UseRamDisk=False, RamDiskSizeMb=4096, TempPath=str(temp), Parallelism=1))
    with app.open('rb') as stream:
        digest = hashlib.file_digest(stream, 'sha256').hexdigest()
    report = dict(status='running', executable=str(source), sha256=digest, cases=[], checks=[],
                  scope='Synthetic fixtures validate released GUI behavior; user archive/root cause not yet available')
    process = subprocess.Popen([str(app)], cwd=out, env=dict(os.environ, LOCALAPPDATA=str(out/'localappdata')))
    U = ui.U
    U.GetWindowLongW.argtypes = [ui.W.HWND, ctypes.c_int]

    def check(ok, label):
        assert ok, label
        report['checks'].append(label)

    try:
        hwnd = ui.main_window(process)
        items = ui.controls(hwnd)
        for name, archive, password, success in [('wrong-password', encrypted, wrong, False),
                                                ('correct-password', encrypted, correct, True),
                                                ('invalid-format', broken, '', False)]:
            output = out / ('output-' + name)
            ui.set_text(items[100], str(archive))
            ui.set_text(items[101], str(output))
            ui.set_text(items[102], str(temp))
            ui.set_text(items[240], password)
            ui.click(items[125])
            expected = '完成：成功 ' + ('1 个，失败 0 个。' if success else '0 个，失败 1 个。')
            ui.wait(lambda: U.IsWindowEnabled(items[125]) and any(ui.text(child) == expected for child in ui.children(hwnd)),
                    'completion for ' + name, seconds=60)
            raw = ui.export_report(process, hwnd, out / (name + '.txt'), out, check)
            body = raw.decode('utf-8-sig')
            check(correct not in body and wrong not in body, name + ': password values hidden in exported log')
            if success:
                check((output / 'encrypted/marker.txt').read_bytes() == payload, name + ': encrypted content round trip exact')
                check('最终文件已写入' in body, name + ': final directory reported')
            else:
                check('7-Zip 解压失败，退出码 2' in body, name + ': exit code 2 retained')
                check('[引擎错误]' in body, name + ': original native stderr retained')
                check(not any(output.iterdir()), name + ': no partial result published')
            reason_lines = [line for line in body.splitlines()
                            if any(token in line.lower() for token in ('wrong password', 'cannot open', 'is not archive',
                                                                      'can not open', 'headers error', 'data error'))]
            report['cases'].append(dict(case=name,expected_success=success,status='passed',
                                        engine_exit=0 if success else 2,detail_lines=reason_lines[:8],
                                        exported_log=str(out/(name+'.txt'))))
        U.PostMessageW(hwnd, 0x10, 0, 0)
        process.wait(timeout=15)
        assert process.returncode == 0
        report['status'] = 'passed'
    except BaseException as error:
        report.update(status='failed', error=repr(error))
        raise
    finally:
        if process.poll() is None:
            process.kill()
            process.wait()
        report['exit_code'] = process.returncode
        ui.write_json(out / 'summary.json', report)
        print(json.dumps(report, ensure_ascii=False), flush=True)
        shutil.rmtree(engine, ignore_errors=True)
        shutil.rmtree(temp, ignore_errors=True)
    print('SUMMARY_PATH: ' + str(out / 'summary.json'), flush=True)


if __name__ == '__main__':
    main()
