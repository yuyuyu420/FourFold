import 'package:material_ui/material_ui.dart';
import 'package:flutter_test/flutter_test.dart';

import 'package:fourfold/pages/home.dart';
import 'package:fourfold/state.dart';
import 'package:fourfold/theme.dart';
import 'package:fourfold/widgets.dart';

void main() {
  test('设置字段可恢复并写回 JSON', () {
    final state = AppState.preview(settings: {});
    addTearDown(state.dispose);
    state.applySettings(<String, dynamic>{
      'OutputPath': r'D:\输出',
      'DeleteOuter': true,
    });

    expect(state.output, r'D:\输出');
    expect(state.deleteOuter, isTrue);
    expect(state.buildSettings(), containsPair('OutputPath', r'D:\输出'));
    expect(state.buildSettings(), containsPair('DeleteOuter', true));
    final restored = AppState.preview(settings: {});
    addTearDown(restored.dispose);
    restored.applySettings(state.buildSettings());
    expect(restored.output, state.output);
    expect(restored.deleteOuter, isTrue);
    restored.applySettings(<String, dynamic>{});
    expect(restored.output, isEmpty);
    expect(restored.deleteOuter, isFalse);
  });

  test('临时目录留空时跟随输出并在重载后保持自动', () {
    final state = AppState.preview(settings: {});
    addTearDown(state.dispose);
    for (final settings in <Map<String, dynamic>>[
      <String, dynamic>{'OutputPath': r'E:\解压输出'},
      <String, dynamic>{'OutputPath': r'E:\解压输出', 'TempPath': null},
      <String, dynamic>{'OutputPath': r'E:\解压输出', 'TempPath': ''},
    ]) {
      state.applySettings(settings);
      expect(state.temp, isEmpty);
      expect(state.effectiveTemp, r'E:\解压输出');
      state.setOutput(r'F:\新的输出');
      expect(state.effectiveTemp, r'F:\新的输出');
      expect(state.buildSettings()['TempPath'], isEmpty);
      final restored = AppState.preview(settings: {});
      restored.applySettings(state.buildSettings());
      expect(restored.effectiveTemp, r'F:\新的输出');
      restored.setOutput(r'E:\重新选择');
      expect(restored.effectiveTemp, r'E:\重新选择');
      restored.dispose();
    }
  });

  test('手动临时目录保留，清空后恢复跟随输出', () {
    final state = AppState.preview(settings: {});
    addTearDown(state.dispose);
    state.applySettings(<String, dynamic>{
      'OutputPath': r'E:\输出',
      'TempPath': r'R:\手动缓存',
    });
    state.setOutput(r'F:\输出');
    expect(state.temp, r'R:\手动缓存');
    expect(state.effectiveTemp, r'R:\手动缓存');
    final restored = AppState.preview(settings: {});
    addTearDown(restored.dispose);
    restored.applySettings(state.buildSettings());
    expect(restored.effectiveTemp, r'R:\手动缓存');
    restored.setTemp('');
    expect(restored.effectiveTemp, r'F:\输出');
    expect(restored.buildSettings()['TempPath'], isEmpty);
    restored.setTemp('   ');
    expect(restored.effectiveTemp, r'F:\输出');
  });

  testWidgets('层上限与自动停止提示在深浅色及窄布局中可见并保留设置契约', (tester) async {
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    for (final palette in [AppPalette.light, AppPalette.dark]) {
      for (final size in [const Size(1180, 840), const Size(820, 1080)]) {
        tester.view.physicalSize = size;
        final state = AppState.preview(settings: {});
        final settingsKeys = state.buildSettings().keys.toSet();
        await tester.pumpWidget(MaterialApp(
          theme: buildTheme(palette),
          home: HomePage(state: state, onThemeChanged: (_) {}),
        ));
        await tester.pumpAndSettle();
        expect(find.textContaining('启用层为上限'), findsOneWidget);
        final stopHelp = find.textContaining('遇到内容目录即停止');
        expect(stopHelp, findsOneWidget);
        await tester.ensureVisible(stopHelp);
        await tester.pumpAndSettle();
        expect(stopHelp.hitTestable(), findsOneWidget);
        expect(find.textContaining('当前解压根目录的外包装'), findsOneWidget);
        expect(find.textContaining('内部素材 ZIP 保留'), findsOneWidget);
        expect(tester.widgetList<MacCheck>(find.byType(MacCheck)).map((check) => check.value),
            [true, true, true, true, false, false, false, false]);
        final naming = find.text('按倒数第二层归档名建文件夹');
        await tester.ensureVisible(naming);
        await tester.tap(find.byType(MacSwitch).first);
        await tester.pumpAndSettle();
        expect(state.buildSettings(), containsPair('FolderPerArchive', false));
        expect(state.buildSettings().keys.toSet(), settingsKeys);
        expect(tester.takeException(), isNull);
        await tester.pumpWidget(const SizedBox.shrink());
        state.dispose();
      }
    }
  });

  testWidgets('开关与实时速度', (tester) async {
    tester.view.physicalSize = const Size(1180, 840);
    tester.view.devicePixelRatio = 1.0;
    addTearDown(tester.view.reset);

    final state = AppState.preview();
    await tester.pumpWidget(
      MaterialApp(
        theme: buildTheme(AppPalette.light),
        home: AnimatedBuilder(
          animation: state,
          builder: (context, _) => HomePage(state: state, onThemeChanged: (_) {}),
        ),
      ),
    );
    await tester.pumpAndSettle();

    expect(find.byType(MacSwitch), findsNWidgets(3));
    expect(find.byType(MacCheck), findsWidgets);
    expect(find.text('按倒数第二层归档名建文件夹'), findsOneWidget);
    expect(find.text('输出目录 / 倒数第二层归档名 / …'), findsOneWidget);
    final namingHelp = find.byTooltip('按各分支实际处理层数取倒数第二层归档名；四层取第三层、六层取第五层、八层取第七层；提前停止按实际层数，仅一层用该层名。');
    expect(namingHelp, findsOneWidget);
    await tester.longPress(find.text('按倒数第二层归档名建文件夹'));
    await tester.pumpAndSettle();
    expect(find.textContaining('四层取第三层、六层取第五层、八层取第七层'), findsOneWidget);
    expect(state.buildDiagnosticReport(), contains('按倒数第二层归档名建文件夹：true'));
    expect(state.buildSettings(), containsPair('FolderPerArchive', true));
    expect(find.text('成功后删除最外层原文件'), findsOneWidget);
    expect(find.text('任务 1 / 3'), findsOneWidget);
    expect(find.text('当前阶段 46%'), findsOneWidget);
    expect(find.textContaining('写入 96.0 MB/s'), findsOneWidget);
    expect(find.textContaining('读取 48.0 MB/s'), findsOneWidget);
    expect(find.textContaining('96.0 MB/s'), findsOneWidget);

    state.setFolderPerArchive(false);
    state.setDeleteOuter(true);
    await tester.pumpAndSettle();
    expect(find.text('关闭后直接放进输出目录'), findsOneWidget);
    expect(find.text('成功后删除原 .enc'), findsOneWidget);
  });

  testWidgets('fresh settings display all defaults and explicit output can restore automatic mode', (tester) async {
    tester.view.physicalSize = const Size(1180, 840);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    final state = AppState.preview(settings: {'OutputPath': r'E:\chosen'});
    addTearDown(state.dispose);
    state.setInput(r'D:\first\sample.enc');
    await tester.pumpWidget(MaterialApp(
      theme: buildTheme(AppPalette.light),
      home: AnimatedBuilder(
        animation: state,
        builder: (context, _) => HomePage(state: state, onThemeChanged: (_) {}),
      ),
    ));
    await tester.pumpAndSettle();
    final fields = tester.widgetList<TextField>(find.byType(TextField))
        .where((field) => field.obscureText).toList();
    expect(fields.map((field) => field.controller!.text), ['ikun', '爱坤', '爱坤', 'ikun', '', '', '', '']);
    expect(tester.widgetList<MacCheck>(find.byType(MacCheck)).map((check) => check.value),
        [true, true, true, true, false, false, false, false]);
    expect(find.text('同级'), findsOneWidget);
    await tester.tap(find.text('同级'));
    await tester.pumpAndSettle();
    expect(state.automaticOutput, isTrue);
    expect(state.output, r'D:\first');
    expect(state.buildSettings()['OutputPath'], isEmpty);
    expect(find.text('同级'), findsNothing);
    expect(find.text(r'D:\first'), findsOneWidget);
    state.setInput(r'F:\next\other.enc');
    await tester.pumpAndSettle();
    expect(find.text(r'F:\next'), findsOneWidget);
    expect(state.effectiveTemp, r'F:\next');
    await tester.tap(find.byTooltip('选择预设').first);
    await tester.pumpAndSettle();
    final items = tester.widgetList<PopupMenuItem<String>>(find.byType(PopupMenuItem<String>));
    expect(items.map((item) => (item.child! as Text).data), ['爱坤', 'ikun']);
  });


  testWidgets('actual output branches stay under each source and open exact raw paths', (tester) async {
    tester.view.physicalSize = const Size(1180, 840);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    final state = _OpeningState();
    addTearDown(state.dispose);
    state.setLayerPassword(0, 'fixture-path-secret');
    state.setInput(r'D:\incoming\first.enc');
    final longPath = r'D:\actual\fixture-path-secret\' + ('long-directory-' * 20) + r';；😀\branch';
    final firstPaths = [longPath, r'E:\actual;second\分支二'];
    const otherPath = r'F:\independent\分支三；😀';
    await state.applyPoll({
      'events': [
        {'kind': 'task_outputs', 'index': 0, 'input': state.input, 'outputs': firstPaths},
        {'kind': 'task_outputs', 'index': 1, 'input': r'E:\incoming\second.enc', 'outputs': [otherPath]},
      ],
      'done': true,
      'report': {'succeeded': 2, 'failures': [], 'outputs': [...firstPaths, otherPath]},
    });
    await tester.pumpWidget(MaterialApp(
      theme: buildTheme(AppPalette.light),
      home: AnimatedBuilder(
        animation: state,
        builder: (context, _) => HomePage(state: state, onThemeChanged: (_) {}),
      ),
    ));
    await tester.pumpAndSettle();
    await tester.ensureVisible(find.text('任务列表'));
    await tester.pumpAndSettle();
    final first = find.byKey(const ValueKey('task-0'));
    final second = find.byKey(const ValueKey('task-1'));
    expect(find.descendant(of: first, matching: find.text(state.input)), findsOneWidget);
    expect(find.descendant(of: second, matching: find.text(r'E:\incoming\second.enc')), findsOneWidget);
    for (var i = 0; i < firstPaths.length; i++) {
      final display = state.displayPath(firstPaths[i]);
      expect(find.descendant(of: first, matching: find.text(display)), findsOneWidget);
      expect(find.descendant(of: second, matching: find.text(display)), findsNothing);
      expect(find.byTooltip(display), findsOneWidget);
      final action = find.byKey(ValueKey('task-open-0-$i'));
      await tester.ensureVisible(action);
      await tester.tap(action);
    }
    final action = find.byKey(const ValueKey('task-open-1-0'));
    await tester.ensureVisible(action);
    await tester.tap(action);
    expect(state.opened, [...firstPaths, otherPath]);
    expect(find.text(longPath), findsNothing);
    expect(find.byTooltip(longPath), findsNothing);
    final label = tester.widget<Text>(find.byKey(const ValueKey('task-output-0-0')));
    expect(label.maxLines, 1);
    expect(label.overflow, TextOverflow.ellipsis);
    expect(label.data, contains('[REDACTED]'));
    await state.applyPoll({'done': true});
    await tester.pumpAndSettle();
    expect(find.text(state.displayPath(longPath)), findsOneWidget);
    expect(tester.takeException(), isNull);
  });

  testWidgets('pending failed and legacy unknown outputs use honest placeholders', (tester) async {
    tester.view.physicalSize = const Size(800, 720);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    final state = _OpeningState();
    addTearDown(state.dispose);
    await state.applyPoll({
      'events': [
        for (var index = 0; index < 3; index++)
          {'kind': 'task', 'index': index, 'state': '准备', 'detail': 'D:\\incoming\\source$index.enc'},
        {'kind': 'task', 'index': 1, 'state': '失败', 'detail': 'fixture failure'},
        {'kind': 'task', 'index': 2, 'state': '完成', 'detail': r'D:\joined;；outputs; E:\branch'},
      ],
    });
    await tester.pumpWidget(MaterialApp(
      theme: buildTheme(AppPalette.light),
      home: HomePage(state: state, onThemeChanged: (_) {}),
    ));
    await tester.pumpAndSettle();
    await tester.ensureVisible(find.text('任务列表'));
    await tester.pumpAndSettle();
    expect(find.text('最终输出目录'), findsNWidgets(3));
    expect(find.text('解压完成后显示'), findsOneWidget);
    expect(find.text('未生成输出目录'), findsOneWidget);
    expect(find.text('原生未返回输出目录'), findsOneWidget);
    for (var index = 0; index < 3; index++) {
      final row = find.byKey(ValueKey('task-$index'));
      expect(find.descendant(of: row, matching: find.text(r'Z:\configured-parent')), findsNothing);
      expect(find.descendant(of: row, matching: find.byType(MacButton)), findsNothing);
    }
    expect(state.opened, isEmpty);
    expect(tester.takeException(), isNull);
  });
}

class _OpeningState extends AppState {
  _OpeningState() : super.preview(settings: {'OutputPath': r'Z:\configured-parent'});
  final List<String> opened = [];

  @override
  void openPath(String path) => opened.add(path);
}
