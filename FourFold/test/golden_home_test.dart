import 'dart:io';

import 'package:material_ui/material_ui.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

import 'package:fourfold/pages/home.dart';
import 'package:fourfold/state.dart';
import 'package:fourfold/theme.dart';

Future<void> _loadFonts() async {
  Future<void> load(String family, List<String> files) async {
    final loader = FontLoader(family);
    var any = false;
    for (final file in files) {
      final f = File(file);
      if (!f.existsSync()) continue;
      loader.addFont(f.readAsBytes().then((bytes) => ByteData.view(bytes.buffer)));
      any = true;
    }
    if (any) await loader.load();
  }

  await load('Segoe UI Variable Text', [r'C:\Windows\Fonts\segoeui.ttf']);
  await load('Segoe UI', [r'C:\Windows\Fonts\segoeui.ttf']);
  await load('Microsoft YaHei UI', [r'C:\Windows\Fonts\simhei.ttf']);
  await load('Cascadia Mono', [r'C:\Windows\Fonts\consola.ttf']);
}

void main() {
  setUpAll(_loadFonts);

  for (final (name, palette) in [('home-light', AppPalette.light), ('home-dark', AppPalette.dark)]) {
    testWidgets('渲染 $name 快照', (tester) async {
      tester.view.physicalSize = const Size(1180, 840);
      tester.view.devicePixelRatio = 1.0;
      addTearDown(tester.view.reset);

      final state = AppState.preview(now: () => DateTime(2026));
      addTearDown(state.dispose);
      await tester.pumpWidget(
        MaterialApp(
          debugShowCheckedModeBanner: false,
          theme: buildTheme(palette),
          home: HomePage(state: state, onThemeChanged: (_) {}),
        ),
      );
      await tester.pump();
      await tester.runAsync(() async {
        final ctx = tester.element(find.byType(HomePage));
        await precacheImage(const AssetImage('assets/logo-mark.png'), ctx);
      });
      await tester.pumpAndSettle();
      expect(find.text('最终输出目录'), findsOneWidget);
      expect(find.text('解压完成后显示'), findsOneWidget);
      expect(find.byKey(const ValueKey('task-0')), findsOneWidget);
      expect(tester.takeException(), isNull);
      await expectLater(find.byType(HomePage), matchesGoldenFile('goldens/$name.png'));
    });
  }
}
