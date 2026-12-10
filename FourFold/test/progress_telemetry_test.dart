import 'dart:io';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:fourfold/pages/home.dart';
import 'package:fourfold/state.dart';
import 'package:fourfold/theme.dart';
import 'package:fourfold/widgets.dart';

const mib = 1024 * 1024;
Map<String, dynamic> work({
  int index = 0,
  int? layer = 3,
  int operation = 1,
  String phase = 'extract',
  String unit = 'percent',
  int completed = 25,
  int? total = 100,
  int elapsed = 1000,
  int? read,
  int? written,
  bool finished = false,
}) => {
  'kind': 'work_progress',
  'index': index,
  'layer': layer,
  'operation': operation,
  'phase': phase,
  'unit': unit,
  'completed': completed,
  'total': total,
  'read_bytes': read,
  'written_bytes': written,
  'elapsed_ms': elapsed,
  'finished': finished,
};
Future<void> poll(AppState state, List<Map<String, dynamic>> events) =>
    state.applyPoll({'events': events});

void main() {
  test(
    'single-file extraction advances 25 to 75 independently of batch progress',
    () async {
      final state = AppState.preview(settings: {});
      addTearDown(state.dispose);
      await poll(state, [
        {'kind': 'progress', 'finished': 0, 'total': 1},
        work(written: 16 * mib, read: 8 * mib),
      ]);
      expect(state.progressValue, .25);
      expect(state.phasePercentText, '当前阶段 25%');
      expect(state.stageContextText, '任务 1 · 第 3 层 · 解压');
      expect(state.filesText, '任务 0 / 1');
      expect(state.workSpeedText, '写入 16.0 MB/s · 读取 8.0 MB/s');
      await poll(state, [
        work(completed: 75, elapsed: 2000, written: 48 * mib, read: 24 * mib),
        {'kind': 'progress', 'finished': 0, 'total': 1},
        {'kind': 'bytes', 'delta': 999 * mib},
      ]);
      expect(state.progressValue, .75);
      expect(state.progress, .75);
      expect(state.phasePercentText, '当前阶段 75%');
      expect(state.workSpeedText, '写入 32.0 MB/s · 读取 16.0 MB/s');
    },
  );

  test(
    'decryption uses plaintext bytes and elapsed time then clears at phase change',
    () async {
      final state = AppState.preview(settings: {});
      addTearDown(state.dispose);
      await poll(state, [
        work(
          phase: 'decrypt',
          unit: 'bytes',
          completed: 32 * mib,
          total: 128 * mib,
          elapsed: 2000,
        ),
      ]);
      expect(state.progressValue, .25);
      expect(state.workAmountText, '已解密 32.0 MB / 128.0 MB');
      expect(state.workSpeedText, '解密 16.0 MB/s');
      await poll(state, [work(operation: 2, completed: 0, elapsed: 0)]);
      expect(state.progressValue, 0);
      expect(state.workSpeedText, '读写速度待测');
      expect(state.workAmountText, isNot(contains('已解密')));
    },
  );

  test(
    'unknown scans stay indeterminate and publish measures items rather than MB',
    () async {
      final state = AppState.preview(settings: {});
      addTearDown(state.dispose);
      await poll(state, [
        work(
          layer: null,
          phase: 'scan',
          unit: 'items',
          completed: 42,
          total: null,
          elapsed: 2000,
        ),
      ]);
      expect(state.progressValue, isNull);
      expect(state.phasePercentText, '当前阶段 计算中');
      expect(state.stageContextText, '任务 1 · 扫描后续归档');
      expect(state.workAmountText, '42 项');
      expect(state.workSpeedText, '扫描 21.0 项/s');
      await poll(state, [
        work(
          layer: null,
          operation: 2,
          phase: 'publish',
          unit: 'items',
          completed: 50,
          total: 200,
          elapsed: 500,
          written: 999 * mib,
        ),
      ]);
      expect(state.progressValue, .25);
      expect(state.workAmountText, '50 / 200 项');
      expect(state.workSpeedText, '整理 100.0 项/s');
      expect(state.workSpeedText, isNot(contains('B/s')));
    },
  );

  test(
    'prepare unknown totals and empty known phases do not invent work',
    () async {
      final state = AppState.preview(settings: {});
      addTearDown(state.dispose);
      await poll(state, [
        work(
          layer: null,
          phase: 'prepare',
          unit: 'items',
          completed: 0,
          total: null,
          elapsed: 0,
        ),
      ]);
      expect(state.phasePercentText, '当前阶段 计算中');
      expect(state.workSpeedText, '准备 0.0 项/s');
      await poll(state, [
        work(
          layer: null,
          phase: 'prepare',
          unit: 'items',
          completed: 0,
          total: null,
          finished: true,
        ),
      ]);
      expect(state.phasePercentText, '当前阶段 已完成');
      expect(state.progressValue, isNull);
      await poll(state, [
        work(
          operation: 2,
          layer: null,
          phase: 'publish',
          unit: 'items',
          completed: 0,
          total: 0,
          elapsed: 0,
        ),
      ]);
      expect(state.progressValue, 0);
      await poll(state, [
        work(
          operation: 2,
          layer: null,
          phase: 'publish',
          unit: 'items',
          completed: 0,
          total: 0,
          elapsed: 1,
          finished: true,
        ),
      ]);
      expect(state.progressValue, 1);
      expect(state.phasePercentText, '当前阶段 100%');
    },
  );

  test(
    'IO rates use deltas and become zero for stalled samples or event silence',
    () async {
      var now = DateTime(2026);
      final state = AppState.preview(settings: {}, now: () => now);
      addTearDown(state.dispose);
      await poll(state, [work(written: 20 * mib, read: 10 * mib)]);
      await poll(state, [
        work(completed: 50, elapsed: 2000, written: 60 * mib, read: 14 * mib),
      ]);
      expect(state.workSpeedText, '写入 40.0 MB/s · 读取 4.0 MB/s');
      await poll(state, [
        work(completed: 50, elapsed: 3000, written: 60 * mib, read: 14 * mib),
      ]);
      expect(state.workSpeedText, '写入 0 B/s · 读取 0 B/s');
      await poll(state, [
        work(completed: 75, elapsed: 4000, written: 100 * mib, read: 18 * mib),
      ]);
      expect(state.workSpeedText, contains('40.0 MB/s'));
      now = now.add(const Duration(milliseconds: 1500));
      await poll(state, []);
      expect(state.workSpeedText, '写入 0 B/s · 读取 0 B/s');
      expect(state.progressValue, .75);
    },
  );

  test(
    'retry resets counters and late operation or elapsed samples are ignored',
    () async {
      final state = AppState.preview(settings: {});
      addTearDown(state.dispose);
      await poll(state, [work(completed: 75, written: 75 * mib)]);
      await poll(state, [
        work(operation: 2, completed: 0, elapsed: 0, written: 0),
      ]);
      expect(state.progressValue, 0);
      expect(state.workSpeedText, '写入 0 B/s');
      expect(state.stageContextText, contains('重试 1'));
      await poll(state, [work(operation: 1, completed: 99, written: 99 * mib)]);
      expect(state.activeWork!.operation, 2);
      expect(state.progressValue, 0);
      await poll(state, [
        work(operation: 2, completed: 50, elapsed: 2000, written: 20 * mib),
      ]);
      await poll(state, [
        work(operation: 2, completed: 60, elapsed: 1000, written: 40 * mib),
      ]);
      expect(state.activeWork!.completed, 50);
      expect(state.workSpeedText, '写入 10.0 MB/s');
      await poll(state, [
        work(
          operation: 3,
          layer: 7,
          phase: 'decrypt',
          unit: 'bytes',
          completed: mib,
          total: 4 * mib,
          elapsed: 1000,
        ),
      ]);
      expect(state.activeWork!.attempt, 1);
      expect(state.stageContextText, '任务 1 · 第 7 层 · 解密');
      expect(state.workSpeedText, '解密 1.0 MB/s');
    },
  );

  test(
    'interleaved indexes isolate windows and prefer another running input',
    () async {
      final state = AppState.preview(settings: {});
      addTearDown(state.dispose);
      await poll(state, [
        work(index: 0, written: 10 * mib),
        work(index: 1, written: 80 * mib),
      ]);
      expect(state.activeWork!.index, 1);
      await poll(state, [
        work(index: 0, completed: 75, elapsed: 2000, written: 30 * mib),
      ]);
      expect(state.activeWork!.index, 0);
      expect(state.workSpeedText, '写入 20.0 MB/s');
      expect(state.workByTask[1]!.writeRate, 80 * mib);
      await poll(state, [
        {'kind': 'task', 'index': 0, 'state': '完成', 'detail': 'complete'},
      ]);
      expect(state.activeWork!.index, 1);
      expect(state.progressValue, .25);
      expect(state.workSpeedText, '写入 80.0 MB/s');
      await poll(state, [
        work(
          index: 1,
          completed: 100,
          elapsed: 3000,
          written: 100 * mib,
          finished: true,
        ),
      ]);
      expect(state.tasks[1]?.state, isNot('完成'));
      expect(state.workSpeedText, '写入 0 B/s');
    },
  );

  test('late IO snapshots keep cumulative baselines monotonic', () async {
    final state = AppState.preview(settings: {});
    addTearDown(state.dispose);
    await poll(state, [work(written: 60 * mib, read: 30 * mib)]);
    await poll(state, [work(written: 20 * mib, read: 40 * mib)]);
    expect(state.activeWork!.writtenBytes, 60 * mib);
    expect(state.activeWork!.readBytes, 30 * mib);
    await poll(state, [work(written: 70 * mib, read: 10 * mib)]);
    expect(state.activeWork!.writtenBytes, 60 * mib);
    expect(state.activeWork!.readBytes, 30 * mib);
    await poll(state, [
      work(completed: 50, elapsed: 2000, written: 80 * mib, read: 40 * mib),
    ]);
    expect(state.workSpeedText, '写入 20.0 MB/s · 读取 10.0 MB/s');
    await poll(state, [
      work(completed: 50, elapsed: 3000, written: 70 * mib, read: 40 * mib),
    ]);
    expect(state.activeWork!.elapsedMs, 2000);
    await poll(state, [
      work(completed: 75, elapsed: 4000, written: 100 * mib, read: 60 * mib),
    ]);
    expect(state.workSpeedText, '写入 10.0 MB/s · 读取 10.0 MB/s');
  });

  test(
    'unavailable IO stays distinct from zero and resumes without a spike',
    () async {
      final state = AppState.preview(settings: {});
      addTearDown(state.dispose);
      await poll(state, [work(written: 60 * mib, read: 30 * mib)]);
      await poll(state, [work()]);
      expect(state.activeWork!.writtenBytes, isNull);
      expect(state.activeWork!.readBytes, isNull);
      expect(state.workSpeedText, '读写速度待测');
      await poll(state, [
        work(completed: 50, elapsed: 2000, written: 80 * mib, read: 40 * mib),
      ]);
      expect(state.workSpeedText, '读写速度待测');
      await poll(state, [
        work(completed: 75, elapsed: 3000, written: 90 * mib, read: 45 * mib),
      ]);
      expect(state.workSpeedText, '写入 10.0 MB/s · 读取 5.0 MB/s');
    },
  );

  test(
    'same-millisecond finished telemetry stays finished and retry can restart',
    () async {
      final state = AppState.preview(settings: {});
      addTearDown(state.dispose);
      await poll(state, [
        work(completed: 100, finished: true, written: 100 * mib),
      ]);
      await poll(state, [work(completed: 100, written: 100 * mib)]);
      expect(state.activeWork!.finished, isTrue);
      expect(state.workSpeedText, '写入 0 B/s');
      await poll(state, [
        work(operation: 2, completed: 0, elapsed: 0, written: 0),
      ]);
      expect(state.activeWork!.finished, isFalse);
      expect(state.progressValue, 0);
    },
  );

  test(
    'phase finish preserves busy state until Task or Report, outputs survive success',
    () async {
      final state = AppState.preview(settings: {});
      addTearDown(state.dispose);
      state.busy = true;
      await poll(state, [work(completed: 100, finished: true)]);
      expect(state.busy, isTrue);
      expect(state.filesDone, 0);
      expect(state.tasks, isEmpty);
      await poll(state, [
        work(
          operation: 2,
          layer: null,
          phase: 'publish',
          unit: 'items',
          completed: 20,
          total: 20,
          elapsed: 1000,
          finished: true,
        ),
      ]);
      await state.applyPoll({
        'events': [
          {
            'kind': 'task_outputs',
            'index': 0,
            'input': r'D:\input.enc',
            'outputs': [r'D:\out\third'],
          },
          {
            'kind': 'task',
            'index': 0,
            'state': '完成',
            'detail': r'D:\out\third',
          },
          {'kind': 'progress', 'finished': 1, 'total': 1},
        ],
        'done': true,
        'report': {
          'succeeded': 1,
          'failures': [],
          'outputs': [r'D:\out\third'],
        },
      });
      expect(state.busy, isFalse);
      expect(state.progressValue, 1);
      expect(state.workSpeedText, '整理 0.0 项/s');
      expect(state.tasks[0]!.outputs, [r'D:\out\third']);
      expect(state.outputPaths, [r'D:\out\third']);
    },
  );

  test(
    'failed report retains measured fraction and never forces success 100',
    () async {
      final root = await Directory.systemTemp.createTemp('progress-failure-');
      addTearDown(() => root.delete(recursive: true));
      final state = AppState.preview(settings: {}, configDirectory: root.path);
      addTearDown(state.dispose);
      state.busy = true;
      await poll(state, [work(completed: 75, written: 75 * mib)]);
      await state.applyPoll({
        'events': [
          {'kind': 'task', 'index': 0, 'state': '失败', 'detail': 'read failed'},
        ],
        'done': true,
        'report': {
          'succeeded': 0,
          'failures': [
            {'path': 'fixture', 'error': 'read failed'},
          ],
        },
      });
      expect(state.progressValue, .75);
      expect(state.phasePercentText, '当前阶段 75%');
      expect(state.workSpeedText, '写入 0 B/s');
      expect(state.busy, isFalse);
      final finished = AppState.preview(
        settings: {},
        configDirectory: root.path,
      );
      addTearDown(finished.dispose);
      await poll(finished, [work(completed: 100, finished: true)]);
      await finished.applyPoll({
        'done': true,
        'report': {
          'succeeded': 0,
          'failures': [{}],
        },
      });
      expect(finished.progressValue, isNull);
      expect(finished.phasePercentText, isNot(contains('100%')));
    },
  );

  test(
    'new start clears telemetry counters and previous output paths',
    () async {
      final root = await Directory.systemTemp.createTemp('progress-restart-');
      addTearDown(() => root.delete(recursive: true));
      final state = AppState.preview(settings: {}, configDirectory: root.path);
      addTearDown(state.dispose);
      state.input = '${root.path}/input.enc';
      await poll(state, [
        work(completed: 75),
        {
          'kind': 'task_outputs',
          'index': 0,
          'input': state.input,
          'outputs': [r'D:\third'],
        },
      ]);
      await state.start();
      expect(state.hasWorkProgress, isFalse);
      expect(state.workByTask, isEmpty);
      expect(state.outputPaths, isEmpty);
      expect(state.tasks, isEmpty);
      expect(state.progress, 0);
      expect(state.bytesDone, 0);
      expect(state.speed, 0);
    },
  );

  test(
    'legacy bytes and batch fraction work until stage telemetry takes over',
    () async {
      final state = AppState.preview(settings: {});
      addTearDown(state.dispose);
      await poll(state, [
        {'kind': 'progress', 'finished': 1, 'total': 4},
        {'kind': 'bytes', 'delta': 32 * mib},
      ]);
      expect(state.hasWorkProgress, isFalse);
      expect(state.progressValue, .25);
      expect(state.stageContextText, '任务进度');
      expect(state.workAmountText, '已解密 32.0 MB');
      expect(state.filesText, '任务 1 / 4');
      await poll(state, [
        work(completed: 75),
        {'kind': 'progress', 'finished': 4, 'total': 4},
      ]);
      expect(state.progressValue, .75);
      expect(state.filesText, '任务 4 / 4');
    },
  );

  testWidgets(
    'unknown totals animate indeterminately with measured stage units',
    (tester) async {
      tester.view.physicalSize = const Size(1180, 840);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.reset);
      final state = AppState.preview(settings: {});
      addTearDown(state.dispose);
      state.busy = true;
      await poll(state, [
        work(
          phase: 'scan',
          layer: null,
          unit: 'items',
          completed: 10,
          total: null,
        ),
      ]);
      await tester.pumpWidget(
        MaterialApp(
          theme: buildTheme(AppPalette.light),
          home: HomePage(state: state, onThemeChanged: (_) {}),
        ),
      );
      await tester.pump();
      expect(find.text('当前阶段 计算中'), findsOneWidget);
      expect(find.text('扫描 10.0 项/s'), findsOneWidget);
      expect(
        tester.widget<MacProgress>(find.byType(MacProgress)).indeterminate,
        isTrue,
      );
      expect(
        tester
            .widget<LinearProgressIndicator>(
              find.byType(LinearProgressIndicator),
            )
            .value,
        isNull,
      );
      expect(tester.takeException(), isNull);
      await tester.pumpWidget(const SizedBox.shrink());
    },
  );
}
