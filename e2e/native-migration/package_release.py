"""Assemble final runtime/source archives from verified local release artifacts."""
import argparse
import hashlib
import json
import shutil
import tomllib
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
TASK = ROOT / 'e2e/native-migration'


def sha(path):
    digest = hashlib.sha256()
    with path.open('rb') as stream:
        for block in iter(lambda: stream.read(4 * 1024 * 1024), b''):
            digest.update(block)
    return digest.hexdigest()


def copy(source, target):
    target.parent.mkdir(parents=True, exist_ok=True)
    shutil.copy2(source, target)


def archive(folder):
    destination = folder.parent / (folder.name + '.zip')
    with zipfile.ZipFile(destination, 'x', compression=zipfile.ZIP_DEFLATED, compresslevel=6) as output:
        for source in sorted(folder.rglob('*')):
            if source.is_file():
                output.write(source, folder.name + '/' + source.relative_to(folder).as_posix())
    with zipfile.ZipFile(destination) as check:
        if check.testzip() is not None:
            raise ValueError('Archive CRC verification failed')
    return destination


def manifest(folder):
    rows = {path.relative_to(folder).as_posix(): {'bytes': path.stat().st_size, 'sha256': sha(path)}
            for path in sorted(folder.rglob('*')) if path.is_file()}
    (folder / 'SHA256.json').write_text(json.dumps(rows, ensure_ascii=False, indent=2), encoding='utf-8')


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--benchmark', type=Path, required=True)
    parser.add_argument('--ui', type=Path, required=True)
    parser.add_argument('--visual-before', type=Path)
    parser.add_argument('--visual-after', type=Path)
    parser.add_argument('--resources', type=Path)
    parser.add_argument('--visual-review', type=Path)
    parser.add_argument('--theme-dark', type=Path)
    parser.add_argument('--ui-dark', type=Path)
    parser.add_argument('--design-review', type=Path)
    parser.add_argument('--appearance', type=Path)
    parser.add_argument('--error2', type=Path)
    args = parser.parse_args()
    version = tomllib.loads((ROOT / 'FourLayerExtractor.Native/Cargo.toml').read_text(encoding='utf-8'))['package']['version']
    if bool(args.visual_before) != bool(args.visual_after):
        parser.error('--visual-before and --visual-after must be supplied together')
    data = json.loads(args.benchmark.read_text(encoding='utf-8'))
    ui = json.loads((args.ui / 'summary.json').read_text(encoding='utf-8'))
    if data.get('status') != 'passed' or ui.get('status') != 'passed':
        raise ValueError('Only successful benchmark and GUI runs may be packaged')
    if ui.get('sha256') != data['executables']['rust']['sha256']:
        raise ValueError('GUI acceptance differs from the final tested executable')
    for name, filename in [('rust', 'FourLayerExtractor.exe'), ('native_cli', 'fourlayer-cli.exe')]:
        if sha(ROOT / 'dist/native' / filename) != data['executables'][name]['sha256']:
            raise ValueError('Release binary differs from the tested binary: ' + filename)
    validation = json.loads((TASK / 'validation.json').read_text(encoding='utf-8'))
    if validation.get('status') != 'passed' or validation.get('release') != version:
        raise ValueError('Validation record must match the successful release version')
    if validation.get('executable_sha256') != data['executables']['rust']['sha256']:
        raise ValueError('Validation record differs from the tested binary')
    if args.visual_after:
        before = json.loads((args.visual_before / 'summary.json').read_text(encoding='utf-8'))
        after = json.loads((args.visual_after / 'summary.json').read_text(encoding='utf-8'))
        if before.get('status') != 'passed' or after.get('status') != 'passed':
            raise ValueError('Both visual evidence runs must pass')
        if before['work_area'] != after['work_area'] or before['theme'] != after['theme']:
            raise ValueError('Visual captures must share work area and theme')
        if after['exe_sha256'] != data['executables']['rust']['sha256']:
            raise ValueError('Visual evidence differs from the tested binary')
    if args.resources:
        resources = json.loads((args.resources / 'summary.json').read_text(encoding='utf-8'))
        if resources.get('status') != 'passed' or resources.get('exe_sha256') != data['executables']['rust']['sha256']:
            raise ValueError('Resource acceptance must match the tested binary')
    if args.visual_review:
        review = json.loads(args.visual_review.read_text(encoding='utf-8'))
        if review.get('status') != 'passed':
            raise ValueError('Rendered-palette and layout review must pass')
    if args.theme_dark:
        dark = json.loads((args.theme_dark / 'summary.json').read_text(encoding='utf-8'))
        if dark.get('status') != 'passed' or dark.get('exe_sha256') != data['executables']['rust']['sha256']:
            raise ValueError('Dark theme evidence must match the tested binary')
        if dark.get('app_theme') != 'dark':
            raise ValueError('Dark theme evidence must capture the dark app palette')
    if args.ui_dark:
        dark_ui = json.loads((args.ui_dark / 'summary.json').read_text(encoding='utf-8'))
        if dark_ui.get('status') != 'passed' or dark_ui.get('sha256') != data['executables']['rust']['sha256']:
            raise ValueError('Dark GUI acceptance must match the tested binary')
    for label, folder in [('appearance', args.appearance), ('error2', args.error2)]:
        if folder:
            evidence = json.loads((folder / 'summary.json').read_text(encoding='utf-8'))
            if evidence.get('status') != 'passed' or evidence.get('exe_sha256', evidence.get('sha256')) != data['executables']['rust']['sha256']:
                raise ValueError(label + ' acceptance must match the tested binary')
    release = ROOT / 'dist/releases'
    runtime = release / f'FourLayerExtractor-Rust-{version}-win64'
    source = release / f'FourLayerExtractor-Rust-{version}-source'
    runtime.mkdir(parents=True, exist_ok=False)
    source.mkdir(parents=True, exist_ok=False)
    for filename in ['FourLayerExtractor.exe', 'fourlayer-cli.exe']:
        copy(ROOT / 'dist/native' / filename, runtime / filename)
    copy(ROOT / 'FourLayerExtractor.Native/README.zh-CN.md', runtime / 'README.zh-CN.md')
    report = runtime / 'report'
    for filename in ['benchmark.json', 'PERFORMANCE.md', 'summary.csv']:
        copy(args.benchmark.parent / filename, report / filename)
    for filename in ['acceptance-final.log', 'ui-acceptance-final.log', 'native-build-final.log',
                     'managed-build-final.log', 'benchmark-final.log', 'machine-info.json', 'build-info.json', 'native-imports.txt',
                     'native-test-default-run3.log', 'native-test-pass-run3.log', 'native-test-complete-run3.log', 'native-test-final-run3.log',
                     'native-build-run3.log', 'native-build-final-run3.log', 'dotnet-build-run3.log', 'benchmark-run3.log', 'validation.json']:
        copy(TASK / filename, report / filename)
    for filename in ['summary.json', 'geometry.json', 'main-window-after.bmp']:
        copy(args.ui / filename, report / ('ui-' + filename))
    if args.visual_after:
        for label, evidence in [('before', args.visual_before), ('after', args.visual_after)]:
            for path in [evidence / 'summary.json', *sorted(evidence.glob('*.png'))]:
                copy(path, report / ('visual-' + label) / path.name)
    if args.resources:
        copy(args.resources / 'summary.json', report / 'resource-summary.json')
    if args.visual_review:
        copy(args.visual_review, report / 'visual-review.json')
    if args.theme_dark:
        for path in [args.theme_dark / 'summary.json', *sorted(args.theme_dark.glob('*.png'))]:
            copy(path, report / 'visual-dark' / path.name)
    if args.ui_dark:
        copy(args.ui_dark / 'summary.json', report / 'ui-dark-summary.json')
    if args.design_review:
        copy(args.design_review, report / 'APPLE-DESIGN-REVIEW.md')
    for label, folder in [('appearance', args.appearance), ('error2', args.error2)]:
        if folder:
            for path in [folder / 'summary.json', *sorted(folder.glob('*.png'))]:
                copy(path, report / label / path.name)
    if args.appearance:
        for filename in ['CONTRACT.md', 'palette-review.json']:
            copy(TASK / 'dwm-theme' / filename, report / 'design' / filename)
        for filename in ['frozen-hashes.json', 'run3-geometry.json', 'run3-ui.diff', 'run3-build-tests.log', 'APPLE-DESIGN-IMPLEMENTATION-MAPPING.md']:
            copy(TASK / 'dwm-theme/implementation' / filename, report / 'design' / filename)
    native = source / 'FourLayerExtractor.Native'
    for filename in ['Cargo.toml', 'Cargo.lock', 'build.rs', 'CONTRACT.md', 'README.zh-CN.md']:
        copy(ROOT / 'FourLayerExtractor.Native' / filename, native / filename)
    for directory in ['src', 'tests', 'resources', 'tools', '.cargo']:
        for path in (ROOT / 'FourLayerExtractor.Native' / directory).rglob('*'):
            if path.is_file():
                copy(path, native / path.relative_to(ROOT / 'FourLayerExtractor.Native'))
    reference = source / 'FourLayerExtractor'
    for filename in ['FourLayerExtractor.csproj', 'ParanoiaV4.cs', 'PeaZipPassword.cs', 'Program.cs']:
        copy(ROOT / 'FourLayerExtractor' / filename, reference / filename)
    filename = 'peazip_portable-11.4.0.WIN64.zip'
    copy(ROOT / 'FourLayerExtractor/vendor' / filename, reference / 'vendor' / filename)
    bench = source / 'e2e/native-migration'
    for filename in ['benchmark.py', 'summarize.py', 'package_release.py', 'ui_acceptance.py', 'ui_visual_acceptance.py', 'ui_resource_acceptance.py', 'ui_theme_acceptance.py', 'diagnose_sevenzip_error2.py',
                     'ManagedBench.cs', 'ManagedBench.csproj', 'METHOD.md']:
        copy(TASK / filename, bench / filename)
    for path in (ROOT / 'e2e/src').iterdir():
        if path.is_file():
            copy(path, source / 'e2e/src' / path.name)
    artifact_root = ROOT / 'e2e/enc-sharing/artifacts'
    names = ['aes-v3-plain', 'aes-v4-prefix', 'blowfish-v4-prefix']
    runs = [run for run in sorted(artifact_root.iterdir())
            if run.is_dir() and all((run / name / 'first.enc').is_file() for name in names)]
    if runs:
        last = runs[-1]
        for name in names:
            copy(last / name / 'first.enc', source / 'e2e/enc-sharing/artifacts' / last.name / name / 'first.enc')
    for filename in ['EncSharingSmoke.cs', 'EncSharingSmoke.csproj']:
        copy(ROOT / 'e2e/enc-sharing' / filename, source / 'e2e/enc-sharing' / filename)
    for folder in [runtime, source]:
        copy(ROOT / 'LICENSE', folder / 'LICENSE')
        copy(ROOT / 'THIRD-PARTY-NOTICES.md', folder / 'THIRD-PARTY-NOTICES.md')
        for path in (ROOT / 'licenses').rglob('*'):
            if path.is_file():
                copy(path, folder / 'licenses' / path.relative_to(ROOT / 'licenses'))
    shutil.copytree(report, source / 'report')
    copy(ROOT / 'FourLayerExtractor.Native/README.zh-CN.md', source / 'README.zh-CN.md')
    for folder in [runtime, source]:
        manifest(folder)
    artifacts = [archive(runtime), archive(source)]
    standalone = release / f'FourLayerExtractor-Rust-{version}-win64.exe'
    if standalone.exists():
        raise FileExistsError(standalone)
    copy(ROOT / 'dist/native/FourLayerExtractor.exe', standalone)
    if sha(standalone) != data['executables']['rust']['sha256']:
        raise ValueError('Standalone executable copy failed verification')
    artifacts.append(standalone)
    delivery = {path.name: {'bytes': path.stat().st_size, 'sha256': sha(path)} for path in artifacts}
    checksum_json = json.dumps(delivery, ensure_ascii=False, indent=2)
    (release / f'FourLayerExtractor-Rust-{version}-sha256.json').write_text(checksum_json, encoding='utf-8')
    (release / 'delivery-sha256.json').write_text(checksum_json, encoding='utf-8')
    print(json.dumps(delivery, ensure_ascii=False, indent=2))


if __name__ == '__main__':
    main()
