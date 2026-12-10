import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';

import 'package:fourfold/state.dart';

void main() {
  const defaults = ['ikun', '爱坤', '爱坤', 'ikun', '', '', '', ''];
  const enabled = [true, true, true, true, false, false, false, false];

  test(
    'fresh settings show all eight defaults and persist a stable round trip',
    () {
      final state = AppState.preview(settings: {});
      addTearDown(state.dispose);
      expect(state.layers.map((l) => l.password), defaults);
      expect(state.layers.map((l) => l.enabled), enabled);
      expect(state.layers.map((l) => l.engine), List.filled(8, 0));
      expect(state.presets.map((p) => p['Name']), ['爱坤', 'ikun']);
      final restored = AppState.preview(settings: state.buildSettings());
      addTearDown(restored.dispose);
      expect(restored.buildSettings(), state.buildSettings());
      expect(restored.buildSettings()['LastPresetNames'], defaults);
    },
  );

  test(
    'missing and null slots fill defaults while explicit data stays intact',
    () {
      final state = AppState.preview(
        settings: {
          'Entries': [
            {'Name': 'custom', 'Password': 'fixture-custom'},
            {'Name': 'ikun', 'Password': 'fixture-builtin-override'},
          ],
          'LastPasswords': ['', null, 'fixture-layer', null, 'later-secret'],
          'LastPresetNames': ['', 'custom', '', 'ikun'],
          'LayerEnabled': [false, null, true, null, true, false],
          'LayerEngines': [3, null, 2, 99, -1],
        },
      );
      addTearDown(state.dispose);
      expect(state.layers.map((l) => l.password), [
        '',
        'fixture-custom',
        'fixture-layer',
        'fixture-builtin-override',
        'later-secret',
        '',
        '',
        '',
      ]);
      expect(state.layers.map((l) => l.enabled), [
        false,
        true,
        true,
        true,
        true,
        false,
        false,
        false,
      ]);
      expect(state.layers.map((l) => l.engine), [3, 0, 2, 3, 0, 0, 0, 0]);
      expect(
        state.presets.singleWhere((p) => p['Name'] == 'ikun')['Password'],
        'fixture-builtin-override',
      );
      expect(state.buildSettings()['LastPresetNames'], [
        '',
        'custom',
        '',
        'ikun',
        '',
        '',
        '',
        '',
      ]);
    },
  );

  test('explicit blank preset value survives builtin completion', () {
    final state = AppState.preview(
      settings: {
        'Entries': [
          {'Name': 'ikun', 'Password': ''},
        ],
      },
    );
    addTearDown(state.dispose);
    expect(
      state.presets.singleWhere((p) => p['Name'] == 'ikun')['Password'],
      '',
    );
    expect(state.layers.first.password, '');
    expect(state.layers[1].password, '爱坤');
  });

  test('missing lists and null preset fields restore the builtin values', () {
    final state = AppState.preview(
      settings: {
        'Entries': [
          {'Name': 'ikun', 'Password': null},
        ],
        'LastPasswords': null,
        'LastPresetNames': null,
        'LayerEnabled': null,
        'LayerEngines': null,
      },
    );
    addTearDown(state.dispose);
    expect(state.layers.map((l) => l.password), defaults);
    expect(state.layers.map((l) => l.enabled), enabled);
  });

  test(
    'automatic output follows each input parent and persists an empty path',
    () {
      final state = AppState.preview(settings: {});
      addTearDown(state.dispose);
      expect(state.output, isEmpty);
      state.setInput(r'D:\first\one.enc');
      expect(state.output, r'D:\first');
      expect(state.effectiveTemp, r'D:\first');
      expect(state.buildSettings()['OutputPath'], isEmpty);
      state.setInput(r'E:\second\two.zip');
      expect(state.output, r'E:\second');
      final restored = AppState.preview(settings: state.buildSettings());
      addTearDown(restored.dispose);
      expect(restored.output, isEmpty);
      restored.setInput(r'F:\third\three.7z');
      expect(restored.output, r'F:\third');
      expect(restored.effectiveTemp, r'F:\third');
      expect(restored.validate(), isNull);
    },
  );

  test('explicit output survives switches and restart until cleared', () {
    final state = AppState.preview(
      settings: {'OutputPath': r'G:\chosen', 'TempPath': r'R:\cache'},
    );
    addTearDown(state.dispose);
    state.setInput(r'D:\first\one.enc');
    state.setInput(r'E:\second\two.enc');
    expect(state.output, r'G:\chosen');
    expect(state.effectiveTemp, r'R:\cache');
    final restored = AppState.preview(settings: state.buildSettings());
    addTearDown(restored.dispose);
    restored.setInput(r'F:\third\three.enc');
    expect(restored.output, r'G:\chosen');
    restored.setOutput('   ');
    expect(restored.output, r'F:\third');
    expect(restored.effectiveTemp, r'R:\cache');
    restored.setTemp('');
    expect(restored.effectiveTemp, r'F:\third');
    restored.setInput(r'H:\fourth\four.enc');
    expect(restored.effectiveTemp, r'H:\fourth');
    expect(restored.buildSettings()['OutputPath'], isEmpty);
    expect(restored.buildSettings()['TempPath'], isEmpty);
  });

  Future<Directory> isolatedDirectory() async {
    final root = Directory('../.task-artifacts/fourfold-245-ui');
    await root.create(recursive: true);
    final directory = await root.createTemp('diagnostic-test-');
    addTearDown(() => directory.delete(recursive: true));
    return directory;
  }

  AppState diagnosticState(Directory directory) {
    final state = AppState.preview(
      configDirectory: directory.path,
      settings: {
        'Entries': [
          {'Name': 'custom', 'Password': 'fixture-vault-sensitive'},
        ],
        'LastPasswords': ['fixture-layer-sensitive'],
      },
    );
    state.settingsPath =
        '${directory.path}${Platform.pathSeparator}active-settings.json';
    state.setInput(r'D:\incoming\sample.enc');
    addTearDown(state.dispose);
    return state;
  }

  test(
    'failure report retains callback errors through huge engine output and redacts secrets',
    () async {
      final directory = await isolatedDirectory();
      final state = diagnosticState(directory);
      final giant =
          'engine-begin\n${'noise ' * 90000}\nWin32=32 native callback middle fixture-layer-sensitive\n${'noise ' * 90000}\nengine-end';
      await state.applyPoll({
        'events': [
          {'kind': 'task', 'index': 0, 'state': '准备', 'detail': state.input},
          {
            'kind': 'log',
            'text': 'Win32=5 callback root cause fixture-vault-sensitive',
          },
          {
            'kind': 'log',
            'text':
                'password="unknown-field-secret"; LastPasswords=["unknown-list-secret"]; vault=["unknown-vault-secret"]',
          },
          {'kind': 'log', 'text': giant},
          {
            'kind': 'log',
            'text': List.generate(
              2400,
              (i) => 'ERROR engine detail $i ${'noise ' * 15}',
            ).join('\n'),
          },
          for (var i = 0; i < 4600; i++)
            {'kind': 'log', 'text': 'engine progress $i ${'chunk ' * 25}'},
          {
            'kind': 'task',
            'index': 0,
            'state': '失败',
            'detail': 'task failure fixture-layer-sensitive',
          },
        ],
        'done': true,
        'report': {
          'succeeded': 1,
          'failures': [
            {
              'path': state.input,
              'error':
                  'publication failed HRESULT=0x80070005 fixture-layer-sensitive',
            },
          ],
          'outputs': [r'D:\actual\payload', r'D:\actual\payload (2)'],
        },
      });
      final automatic = state.lastFailureLogPath;
      expect(automatic, isNotNull);
      expect(
        File(automatic!).parent.path,
        Directory('${directory.path}${Platform.pathSeparator}logs').path,
      );
      final report = await File(automatic).readAsString();
      expect(report, contains('FourFold ${state.version}'));
      expect(report, contains(state.settingsPath));
      expect(report, contains(r'外层文件：D:\incoming\sample.enc'));
      expect(report, contains(r'输出目录：D:\incoming'));
      expect(report, contains(r'有效临时目录：D:\incoming'));
      expect(report, contains('第8层：关闭 · 引擎 0'));
      expect(report, contains('Win32=5 callback root cause'));
      expect(report, contains('Win32=32 native callback middle'));
      expect(report, contains('publication failed HRESULT=0x80070005'));
      expect(report, contains('原生报告：成功 1 个；失败 1 个'));
      expect(report, contains('已省略'));
      expect(report.length, lessThan(450 * 1024));
      for (final secret in [
        'fixture-layer-sensitive',
        'fixture-vault-sensitive',
        'unknown-field-secret',
        'unknown-list-secret',
        'unknown-vault-secret',
      ]) {
        expect(report, isNot(contains(secret)));
        expect(state.logs.join('\n'), isNot(contains(secret)));
      }
      expect(state.logs.length, lessThanOrEqualTo(4000));
      expect(state.logs.every((line) => line.length <= 4096), isTrue);
      expect(state.status, contains(automatic));
      expect(state.logs.last, contains(automatic));
      expect(state.outputPaths, [
        r'D:\actual\payload',
        r'D:\actual\payload (2)',
      ]);
      expect(state.outputToOpen, r'D:\actual');
      expect(state.busy, isFalse);
      await File(
        automatic,
      ).copy('../.task-artifacts/fourfold-245-ui/failure-report-example.txt');
      final manual = '${directory.path}${Platform.pathSeparator}manual.txt';
      expect(await state.exportLog(manual), manual);
      final exported = await File(manual).readAsString();
      expect(exported, contains('Win32=5 callback root cause'));
      expect(exported, contains('publication failed HRESULT=0x80070005'));
      expect(exported, contains(r'D:\actual\payload (2)'));
      expect(exported, isNot(contains('fixture-vault-sensitive')));
      await File(
        manual,
      ).copy('../.task-artifacts/fourfold-245-ui/manual-report-example.txt');
    },
  );

  test(
    'native polling errors retain preceding callbacks and automatically save',
    () async {
      final directory = await isolatedDirectory();
      final state = diagnosticState(directory);
      await state.applyPoll({
        'events': [
          {'kind': 'log', 'text': 'Win32=87 bad native argument'},
        ],
        'error': 'native task lock failed fixture-vault-sensitive',
      });
      final report = await File(state.lastFailureLogPath!).readAsString();
      expect(report, contains('Win32=87 bad native argument'));
      expect(report, contains('native task lock failed'));
      expect(report, isNot(contains('fixture-vault-sensitive')));
      expect(state.status, contains('原生轮询失败'));
      expect(state.busy, isFalse);
    },
  );

  test(
    'top-level native report error and task-only failures save diagnostics',
    () async {
      for (final response in <Map<String, dynamic>>[
        {
          'done': true,
          'report': {
            'error': 'native report failed: Win32=112 fixture-layer-sensitive',
          },
        },
        {
          'done': true,
          'events': [
            {
              'kind': 'task',
              'index': 0,
              'state': '失败',
              'detail': 'task-only failed Win32=3',
            },
          ],
        },
      ]) {
        final directory = await isolatedDirectory();
        final state = diagnosticState(directory);
        await state.applyPoll(response);
        final report = await File(state.lastFailureLogPath!).readAsString();
        expect(
          report,
          contains(
            response.containsKey('report')
                ? 'Win32=112'
                : 'task-only failed Win32=3',
          ),
        );
        expect(report, isNot(contains('fixture-layer-sensitive')));
      }
    },
  );

  test(
    'automatic log disk failure is visible and manual export retains that failure',
    () async {
      final directory = await isolatedDirectory();
      await File(
        '${directory.path}${Platform.pathSeparator}logs',
      ).writeAsString('occupied');
      final state = diagnosticState(directory);
      await state.applyPoll({
        'done': true,
        'report': {'error': 'native report failure Win32=5'},
      });
      expect(state.lastFailureLogPath, isNull);
      expect(state.status, contains('日志写入失败'));
      expect(state.logs.last, contains('日志写入失败'));
      final manual = '${directory.path}${Platform.pathSeparator}recovered.txt';
      expect(await state.exportLog(manual), manual);
      final report = await File(manual).readAsString();
      expect(report, contains('日志写入失败'));
      expect(report, contains('native report failure Win32=5'));
    },
  );

  test(
    'manual export disk errors are caught and shown without creating a fallback',
    () async {
      final directory = await isolatedDirectory();
      final state = diagnosticState(directory);
      expect(await state.exportLog(directory.path), isNull);
      expect(state.status, contains('日志写入失败'));
      expect(state.logs.last, contains('日志写入失败'));
      expect(state.lastFailureLogPath, isNull);
      expect(await directory.list().toList(), isEmpty);
    },
  );

  test(
    'startup failure saves the same useful report in isolated app data',
    () async {
      final directory = await isolatedDirectory();
      final state = diagnosticState(directory);
      await state.applyPoll({
        'events': [{'kind': 'task_outputs', 'index': 0, 'input': state.input, 'outputs': [r'D:\previous\actual']}],
        'report': {'succeeded': 1, 'failures': [], 'outputs': [r'D:\previous\actual']},
        'done': true,
      });
      expect(state.tasks[0]!.outputs, [r'D:\previous\actual']);
      await state.start();
      expect(state.tasks, isEmpty);
      expect(state.outputPaths, isEmpty);
      expect(state.status, contains('启动失败'));
      expect(state.busy, isFalse);
      expect(state.jobId, isNull);
      final report = await File(state.lastFailureLogPath!).readAsString();
      expect(report, contains('原生核心未返回任务编号'));
      expect(report, contains(state.settingsPath));
      expect(report, contains('第1层：启用 · 引擎 0'));
    },
  );

  test(
    'manual diagnostic export redacts edited historical values and JSON escaped secrets',
    () async {
      final directory = await isolatedDirectory();
      final state = diagnosticState(directory);
      const escapedSecret = 'fixture-line\n"quoted"';
      state.setLayerPassword(0, escapedSecret);
      state.log('native error: ${jsonEncode(escapedSecret)}');
      state.setLayerPassword(0, 'fixture-replacement');
      state.log(
        'native error: fixture-layer-sensitive fixture-replacement fixture-vault-sensitive',
      );
      final path = '${directory.path}${Platform.pathSeparator}redacted.txt';
      expect(await state.exportLog(path), path);
      final report = await File(path).readAsString();
      for (final value in [
        escapedSecret,
        jsonEncode(escapedSecret),
        'fixture-layer-sensitive',
        'fixture-replacement',
        'fixture-vault-sensitive',
      ]) {
        expect(report, isNot(contains(value)));
      }
      expect(report, contains('[REDACTED]'));
    },
  );

  test(
    'open-output target uses actual single output or common parent of every branch',
    () async {
      final state = AppState.preview(settings: {'OutputPath': r'Z:\fallback'});
      addTearDown(state.dispose);
      expect(state.outputToOpen, r'Z:\fallback');
      for (final scenario in [
        ([r'D:\result\one'], r'D:\result\one'),
        ([r'D:\result\tutorial', r'D:\result\game'], r'D:\result'),
        ([r'D:\result\one', r'D:\result\one-more'], r'D:\result'),
        (
          [r'D:\result\one', r'D:\result\two', r'D:\result\nested\three'],
          r'D:\result',
        ),
        ([r'D:\result\one', r'E:\different\two'], r'Z:\fallback'),
      ]) {
        await state.applyPoll({
          'report': {'succeeded': 1, 'failures': [], 'outputs': scenario.$1},
        });
        expect(state.outputPaths, scenario.$1);
        expect(state.outputToOpen, scenario.$2);
      }
    },
  );

  test('draft password typing does not redact ordinary diagnostic words', () {
    final state = AppState.preview(settings: {});
    addTearDown(state.dispose);
    state.setLayerPassword(0, 'f');
    state.setLayerPassword(0, 'fi');
    state.setLayerPassword(0, 'fixture-final-custom');
    state.log('file failed fixture-final-custom');
    final report = state.buildDiagnosticReport();
    expect(report, contains('file failed [REDACTED]'));
    expect(report, isNot(contains('fixture-final-custom')));
  });

  test(
    'every explicit layer engine and flag survives save and restore including later layers',
    () {
      const engines = [3, 2, 1, 0, 1, 2, 3, 0];
      const flags = [false, true, false, true, true, false, true, true];
      final state = AppState.preview(
        settings: {'LayerEngines': engines, 'LayerEnabled': flags},
      );
      addTearDown(state.dispose);
      final restored = AppState.preview(settings: state.buildSettings());
      addTearDown(restored.dispose);
      expect(restored.layers.map((l) => l.engine), engines);
      expect(restored.layers.map((l) => l.enabled), flags);
      expect(restored.buildSettings(), state.buildSettings());
    },
  );

  test('structured outputs stay with their task index and preserve sources out of order', () async {
    final directory = await isolatedDirectory();
    final state = diagnosticState(directory);
    const firstInput = r'D:\incoming\first;；😀.enc';
    const secondInput = r'E:\incoming\second.enc';
    const firstPaths = [r'D:\实际;；😀\fixture-layer-sensitive\分支一', r'F:\另一卷\分支二'];
    const secondPaths = [r'E:\独立;任务\分支三；😀'];
    await state.applyPoll({
      'events': [
        {'kind': 'task_outputs', 'index': 0, 'input': firstInput, 'outputs': firstPaths},
        {'kind': 'task', 'index': 1, 'state': '完成', 'detail': secondPaths.single},
      ],
    });
    expect(state.tasks[0]!.file, firstInput);
    expect(state.tasks[0]!.outputs, firstPaths);
    expect(state.tasks[1]!.file, isEmpty, reason: 'Completion detail is an output, never a source.');
    expect(state.tasks[1]!.outputs, isEmpty, reason: 'Do not parse the flattened detail.');
    await state.applyPoll({
      'events': [
        {'kind': 'task_outputs', 'index': 1, 'input': secondInput, 'outputs': secondPaths},
        {'kind': 'task', 'index': 0, 'state': '解压中', 'detail': firstInput},
        {'kind': 'task', 'index': 1, 'state': '解压中', 'detail': secondInput},
        {'kind': 'task', 'index': 0, 'state': '完成', 'detail': firstPaths.join('; ')},
      ],
      'done': true,
      'report': {'succeeded': 2, 'failures': [], 'outputs': [...secondPaths, ...firstPaths]},
    });
    expect(state.tasks[0]!.file, firstInput);
    expect(state.tasks[1]!.file, secondInput);
    expect(state.tasks[0]!.outputs, firstPaths);
    expect(state.tasks[1]!.outputs, secondPaths);
    expect(state.tasks.values.map((row) => row.state), everyElement('完成'));
    expect(state.outputPaths, [...secondPaths, ...firstPaths]);
    expect(state.displayPath(firstPaths.first), r'D:\实际;；😀\[REDACTED]\分支一');
    final report = state.buildDiagnosticReport();
    expect(report, contains('逐任务最终输出目录'));
    expect(report, contains(r'任务 1：D:\实际;；😀\[REDACTED]\分支一'));
    expect(report, isNot(contains('fixture-layer-sensitive')));
    expect(state.logs.join('\n'), isNot(contains('fixture-layer-sensitive')));
    await state.applyPoll({'done': true});
    expect(state.tasks[0]!.outputs, firstPaths);
    expect(state.tasks[1]!.outputs, secondPaths);
    expect(state.busy, isFalse);
  });

  test('single-input legacy reports attach whole paths without splitting semicolons', () async {
    for (final withCompletion in [false, true]) {
      final state = AppState.preview(settings: {'OutputPath': r'Z:\configured'});
      addTearDown(state.dispose);
      state.setInput(r'D:\incoming\one.enc');
      const paths = [r'D:\final;；😀\branch', r'E:\other-root\branch;two'];
      await state.applyPoll({
        'events': [
          if (withCompletion) {'kind': 'task', 'index': 0, 'state': '完成', 'detail': paths.join('; ')},
        ],
        'done': true,
        'report': {'succeeded': 1, 'failures': [], 'outputs': paths},
      });
      expect(state.tasks[0]!.file, state.input);
      expect(state.tasks[0]!.outputs, paths);
      expect(state.tasks[0]!.state, '完成');
      expect(state.outputToOpen, r'Z:\configured');
    }
  });

  test('batch reports never guess task associations or overwrite structured outputs', () async {
    for (final scenario in ['two rows', 'two successes', 'two total', 'structured']) {
      final state = AppState.preview(settings: {});
      addTearDown(state.dispose);
      state.setInput(r'D:\incoming\one.enc');
      await state.applyPoll({
        'events': [
          {'kind': 'task', 'index': 0, 'state': '解压中', 'detail': state.input},
          if (scenario == 'two rows') {'kind': 'task', 'index': 1, 'state': '解压中', 'detail': r'E:\incoming\two.enc'},
          if (scenario == 'two total') {'kind': 'progress', 'finished': 1, 'total': 2},
          if (scenario == 'structured') {'kind': 'task_outputs', 'index': 0, 'input': state.input, 'outputs': [r'F:\structured;；output']},
        ],
        'report': {'succeeded': scenario == 'two successes' ? 2 : 1, 'failures': [], 'outputs': [r'D:\global\one', r'E:\global\two']},
      });
      expect(state.outputPaths, [r'D:\global\one', r'E:\global\two']);
      expect(state.tasks[0]!.outputs, scenario == 'structured' ? [r'F:\structured;；output'] : isEmpty, reason: scenario);
      if (state.tasks.containsKey(1)) expect(state.tasks[1]!.outputs, isEmpty);
    }
  });

  test('failed tasks keep their source and never use configured or batch paths as output', () async {
    final directory = await isolatedDirectory();
    final state = diagnosticState(directory);
    state.setOutput(r'Z:\configured-parent');
    await state.applyPoll({
      'events': [
        {'kind': 'task', 'index': 0, 'state': '解压中', 'detail': state.input},
        {'kind': 'task', 'index': 0, 'state': '失败', 'detail': 'Win32=5 fixture-layer-sensitive'},
      ],
      'done': true,
      'report': {'succeeded': 1, 'failures': [{'path': state.input, 'error': 'failed'}], 'outputs': [r'E:\another-job\success']},
    });
    expect(state.tasks[0]!.file, state.input);
    expect(state.tasks[0]!.outputs, isEmpty);
    expect(state.tasks[0]!.failed, isTrue);
    expect(state.outputPaths, [r'E:\another-job\success']);
    expect(state.outputToOpen, r'E:\another-job\success');
  });

  test('direct output mode waits for an actual parent path from the native task', () async {
    final state = AppState.preview(settings: {'OutputPath': r'Z:\configured-parent'});
    addTearDown(state.dispose);
    state.setInput(r'D:\incoming\one.enc');
    state.setFolderPerArchive(false);
    await state.applyPoll({
      'events': [
        {'kind': 'task', 'index': 0, 'state': '解压中', 'detail': state.input},
        {'kind': 'task', 'index': 0, 'state': '完成', 'detail': state.output},
      ],
    });
    expect(state.tasks[0]!.outputs, isEmpty);
    await state.applyPoll({
      'events': [
        {'kind': 'task_outputs', 'index': 0, 'input': state.input, 'outputs': [state.output]},
      ],
    });
    expect(state.tasks[0]!.outputs, [r'Z:\configured-parent']);
    expect(state.tasks[0]!.file, state.input);
  });
}
