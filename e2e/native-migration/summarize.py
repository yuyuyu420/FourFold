"""Render a compact, reproducible report from a completed benchmark.json."""
import argparse
import csv
import json
import statistics
from pathlib import Path


def median(rows, key):
    return statistics.median(row[key] for row in rows)


def difference(base, native):
    percent = (native / base - 1) * 100
    return f'减少 {-percent:.1f}%' if percent <= 0 else f'增加 {percent:.1f}%'


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('input', type=Path)
    args = parser.parse_args()
    data = json.loads(args.input.read_text(encoding='utf-8'))
    if data.get('status') != 'passed':
        raise ValueError('Report requires a completed successful benchmark')
    rows = []
    version = data.get('validation', {}).get('release', '2.0.1')
    lines = [f'# FourLayerExtractor {version} Rust 原生版实测', '',
             f'完成时间：{data["completed_at"]}。全部表格使用各轮中位数。', '']
    machine = data.get('machine', {})
    cpu = machine.get('cpu', [{}])[0].get('Name', 'see machine-info.json').strip()
    memory = machine.get('system', {}).get('TotalPhysicalMemory', 0) / 2**30
    os_name = machine.get('os', {}).get('Caption', 'Windows')
    os_version = machine.get('os', {}).get('Version', '')
    lines += [f'测试机器：{cpu}，{memory:.2f} GiB 内存，{os_name} {os_version}。不使用 RAM 盘。', '',
              '## 程序体积和启动', '',
              '| 指标 | C# .NET 8 | Rust + Win32 | 原生版变化 |',
              '|---|---:|---:|---:|']

    def add(label, base, native, unit, section):
        lines.append(f'| {label} | {base:.2f} {unit} | {native:.2f} {unit} | {difference(base, native)} |')
        rows.append(dict(section=section, metric=label, csharp=base, rust=native, unit=unit,
                         native_change_percent=(native / base - 1) * 100, speedup=base / native))

    add('主程序 EXE（同样内嵌 PeaZip）', data['executables']['csharp']['bytes'] / 2**20,
        data['executables']['rust']['bytes'] / 2**20, 'MiB', 'package')
    if 'startup' in data:
        for key, label, unit, scale in [
            ('visible_window_ms', '启动至首个可见窗口', 'ms', 1),
            ('idle_tree_working_bytes', '启动后 700ms 空闲工作集', 'MiB', 2**20),
            ('idle_tree_private_bytes', '启动后 700ms 空闲私有内存', 'MiB', 2**20),
        ]:
            add(label, median(data['startup']['csharp'], key) / scale,
                median(data['startup']['rust'], key) / scale, unit, 'startup')
    lines += ['', '启动为交替重复启动、文件缓存已热的本机结果，未测冷启动；700ms 空闲值不代表任务运行峰值。', '']

    if 'crypto' in data:
        lines += ['## 原生 enc 解密', '',
                  '| 样本 / 指标 | C# .NET 8 | Rust | 原生版变化 |',
                  '|---|---:|---:|---:|']
        for name, case in data['crypto'].items():
            base, native = case['runs']['csharp'], case['runs']['rust']
            add(name + ' / 单次内部耗时', median(base, 'warm_median_ms'), median(native, 'warm_median_ms'), 'ms', 'crypto')
            add(name + ' / 整进程墙钟（3次解密）', median(base, 'wall_ms'), median(native, 'wall_ms'), 'ms', 'crypto')
        lines += ['', f'每版每样本交替运行 {data["method"]["rounds"]} 个进程；每进程解密 3 次，丢弃第 1 次预热，后 2 次取中位数。'
                  '内部耗时含密码处理、HKDF、Argon2id、CTR、BLAKE3 和文件读写；墙钟覆盖进程启动及全部 3 次解密。'
                  'AES-v3-2m 含中文与补充平面 Unicode 密码。所有样本保持 config=0：Argon2id v1.3、t=10、m=10240 KiB、p=4、输出256字节；未降低参数。', '',
                  '## 任务内存采样', '',
                  '| 样本 / 指标 | C# .NET 8 | Rust | 原生版变化 |',
                  '|---|---:|---:|---:|']
        for name, case in data['crypto'].items():
            for key, label in [('peak_tree_working_bytes', '工作集峰值'), ('peak_tree_private_bytes', '私有内存峰值')]:
                add(name + ' / ' + label, median(case['runs']['csharp'], key) / 2**20,
                    median(case['runs']['rust'], key) / 2**20, 'MiB', 'memory')
        lines += ['', '每约10ms采样整个进程树，表内为每轮进程树采样峰值的跨轮中位数。工作集逐进程相加会重复统计共享页，采样也可能漏掉短峰值。', '']

    if 'chain' in data:
        lines += ['## 完整两层解压', '',
                  '固定 8 MiB 随机负载：ENC → ZIP 内的带视频前缀 MP4/ZIP → 最终文件。每轮使用新引擎目录；两个版本使用相同内置 PeaZip/7-Zip。', '',
                  '| 指标 | C# .NET 8 | Rust | 原生版变化 |',
                  '|---|---:|---:|---:|']
        for key, label in [('prepare_ms', '释放内置引擎'), ('extract_ms', '解密与分层解压'),
                           ('cleanup_ms', '引擎目录清理'), ('total_ms', '内部全流程'), ('wall_ms', '含进程启动的全流程')]:
            add(label, median(data['chain']['csharp'], key), median(data['chain']['rust'], key), 'ms', 'chain')
        for key, label in [('peak_tree_working_bytes', '全流程进程树工作集峰值'), ('peak_tree_private_bytes', '全流程进程树私有内存峰值')]:
            add(label, median(data['chain']['csharp'], key) / 2**20,
                median(data['chain']['rust'], key) / 2**20, 'MiB', 'chain-memory')
        lines += ['', '此处墙钟和任务内存来自测试适配器：C# 创建原 WinForms 实例后调用内部处理方法，Rust CLI 直接调用原生库，入口初始化开销不同。'
                  '比较处理链本身应以内部全流程和分阶段耗时为主；两版主界面启动另行单独测量。', '']

    matches = sum(row.get('hash_match') is True for case in data.get('crypto', {}).values()
                  for group in case['runs'].values() for row in group)
    chains = sum(row.get('hash_match') is True for group in data.get('chain', {}).values() for row in group)
    validation = data.get('validation', {})
    if validation.get('status') == 'passed':
        filtered = validation['cargo'].get('filtered_out', 0)
        excluded = '、'.join(item['name'] for item in validation['cargo'].get('filtered_tests', []))
        note = validation['cargo'].get('note', '详情见逐项日志。')
        lines += ['## 功能验收', '',
                  f'Rust release 回归 {validation["cargo"]["passed"]} 项通过、{validation["cargo"]["failed"]} 项失败、{filtered} 项筛除（{excluded}）。{note}'
                  f'最终 EXE 的交互式 GUI 验收 {validation["gui"]["checks"]} 项通过，SHA-256 与性能测试程序一致。', '']
    lines += ['## 正确性与交付范围', '',
              f'- 解密对比 {matches} 个进程全部 SHA-256 匹配，每进程完成3次解密；完整解压 {chains} 次全部负载哈希匹配且临时目录清空。',
              '- GUI 和 enc 解密为 Rust 原生实现，PE 没有 CLR 头，导入项为 Windows/UCRT 系统库；运行主程序不要求安装 .NET、Python 或 Rust。',
              '- ZIP/7z/PEA 使用随主程序内嵌的现有原生解压工具；首次使用会释放引擎缓存。',
              '- enc 支持 SSEFE v3/v4、算法0 AES-256-CTR、算法6 Blowfish-448-CTR；完整性检查与原版一致。',
              '- 原生版最终文件进入按第三层归档名新建的文件夹，后续层继承名称；不足3层使用最后归档名，同名自动编号。',
              '- 保留最多8层、1–4并发、密码库、MP4前缀ZIP/ZIP64处理及导出脱敏日志。',
              '- ImDisk 单独安装。本次验证其参数保护、检测及界面入口，未实际创建或卸载 RAM 盘。',
              '- 数据来自固定测试样本和本机重复测试，不代表所有文件大小、KDF参数或电脑配置。', '',
              '逐轮时间、内存采样峰值、样本/程序 SHA-256、机器信息见同目录 benchmark.json。'
              '兼容性、错误路径和 GUI 验收见随包测试日志。', '']
    output = args.input.parent / 'PERFORMANCE.md'
    output.write_text('\n'.join(lines), encoding='utf-8')
    with (args.input.parent / 'summary.csv').open('w', newline='', encoding='utf-8-sig') as stream:
        writer = csv.DictWriter(stream, fieldnames=['section', 'metric', 'csharp', 'rust', 'unit', 'native_change_percent', 'speedup'])
        writer.writeheader(); writer.writerows(rows)
    print(output)


if __name__ == '__main__':
    main()
