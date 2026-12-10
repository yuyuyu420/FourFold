import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:fourfold/pages/home.dart';
import 'package:fourfold/state.dart';
import 'package:fourfold/theme.dart';
import 'package:fourfold/widgets.dart';

void main() {
  test(
    'all selected Unicode and delimiter paths reach the real request builder',
    () {
      final state = AppState.preview(settings: {});
      addTearDown(state.dispose);
      const first = r'D:\输入 目录\第一 个 😀.zip';
      const second = r'D:\输入 目录\second;part.zip';
      state.setInputs([first, second, first, '']);
      expect(state.inputs, [first, second]);
      expect(state.input, first);
      expect(state.output, File(first).parent.path);
      expect(state.inputText, '已选择 2 个文件 · $first');
      expect(() => state.inputs.add('extra'), throwsUnsupportedError);
      final request = state.buildRequest();
      expect(request['inputs'], [first, second]);
      expect(request['parallelism'], state.parallel);
      expect(request['delete_outer'], isFalse);
      state.setInput(second);
      expect(state.inputs, [second]);
      expect(request['inputs'], [first, second]);
      state.input = first;
      expect(state.buildRequest()['inputs'], [first]);
      state.setInput('');
      expect(state.inputs, isEmpty);
      expect(state.validate(), '请选择要解压的外层文件');
    },
  );

  testWidgets(
    'outer picker requests files, keeps selection on cancel, and replaces it on reselect',
    (tester) async {
      tester.view.physicalSize = const Size(1180, 840);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.reset);
      final state = AppState.preview(settings: {});
      addTearDown(state.dispose);
      const first = r'D:\输入 目录\第一 个 😀.zip';
      const second = r'D:\输入 目录\second;part.zip';
      final responses = <Map<String, dynamic>>[
        {
          'paths': [first, second],
          'path': first,
        },
        {'cancelled': true},
        {'paths': <String>[]},
        {'error': 'fixture picker error'},
        {
          'paths': [second],
          'path': second,
        },
      ];
      final calls = <List<String>>[];
      await tester.pumpWidget(
        MaterialApp(
          theme: buildTheme(AppPalette.light),
          home: AnimatedBuilder(
            animation: state,
            builder: (context, _) => HomePage(
              state: state,
              onThemeChanged: (_) {},
              pathPicker: (kind, initial) async {
                calls.add([kind, initial]);
                return responses.removeAt(0);
              },
            ),
          ),
        ),
      );
      Future<void> pick() async {
        await tester.tap(find.widgetWithText(MacButton, '选择…').first);
        await tester.pumpAndSettle();
      }

      await pick();
      expect(calls.first, ['files', '']);
      expect(state.inputs, [first, second]);
      expect(find.text('已选择 2 个文件 · $first'), findsOneWidget);
      expect(state.buildRequest()['inputs'], [first, second]);
      for (var i = 0; i < 3; i++) {
        await pick();
        expect(state.inputs, [first, second]);
        expect(calls.last, ['files', File(first).parent.path]);
      }
      await pick();
      expect(state.inputs, [second]);
      expect(find.text(second), findsWidgets);
      expect(state.buildRequest()['inputs'], [second]);
      expect(tester.takeException(), isNull);
    },
  );
}
