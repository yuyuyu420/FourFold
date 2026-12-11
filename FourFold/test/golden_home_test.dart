import 'dart:convert';
import 'dart:io';
import 'dart:ui' as ui;

import 'package:material_ui/material_ui.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

import 'package:fourfold/pages/home.dart';
import 'package:fourfold/state.dart';
import 'package:fourfold/theme.dart';

Future<void> _loadFonts() async {
  final manifest = jsonDecode(await rootBundle.loadString('FontManifest.json')) as List<dynamic>;
  for (final family in manifest.cast<Map<String, dynamic>>()) {
    final loader = FontLoader(family['family'] as String);
    for (final font in (family['fonts'] as List<dynamic>).cast<Map<String, dynamic>>()) {
      loader.addFont(rootBundle.load(font['asset'] as String));
    }
    await loader.load();
  }

  Future<void> load(String family, List<String> files) async {
    final loader = FontLoader(family);
    final fonts = Platform.environment['WINDIR'] ?? r'C:\Windows';
    for (final file in files) {
      final f = File('$fonts\\Fonts\\$file');
      loader.addFont(f.readAsBytes().then(ByteData.sublistView));
    }
    await loader.load();
  }

  await load('Segoe UI Variable Text', ['SegUIVar.ttf']);
  await load('Segoe UI', ['segoeui.ttf', 'seguisb.ttf', 'segoeuib.ttf']);
  await load('Microsoft YaHei UI', ['msyh.ttc', 'msyhbd.ttc']);
  await load('Cascadia Mono', ['CascadiaMono.ttf']);
  await load('Consolas', ['consola.ttf', 'consolab.ttf']);
}

Future<List<int>> _glyphPixels(String glyph, TextStyle style) async {
  final painter = TextPainter(
    text: TextSpan(text: glyph, style: style.copyWith(color: Colors.black, fontSize: 24)),
    textDirection: TextDirection.ltr,
  )..layout();
  final recorder = ui.PictureRecorder();
  painter.paint(Canvas(recorder), Offset.zero);
  final picture = recorder.endRecording();
  final image = await picture.toImage(48, 48);
  final pixels = (await image.toByteData())!.buffer.asUint8List().toList();
  painter.dispose();
  image.dispose();
  picture.dispose();
  return pixels;
}

Future<void> _expectFontGlyphs(WidgetTester tester) async {
  final logStyle = tester.widgetList<SelectableText>(find.byType(SelectableText)).last.style!;
  final coverage = await tester.runAsync(() async {
    final pairs = [
      (String.fromCharCode(Icons.brightness_6.codePoint),
       String.fromCharCode(Icons.folder_open.codePoint),
       TextStyle(fontFamily: Icons.brightness_6.fontFamily)),
      ('解', '目', logStyle),
    ];
    final distinct = <bool>[];
    for (final (first, second, style) in pairs) {
      final a = await _glyphPixels(first, style);
      final b = await _glyphPixels(second, style);
      distinct.add(a.asMap().entries.any((entry) => entry.value != b[entry.key]));
    }
    return distinct;
  });
  expect(coverage, [true, true], reason: 'MaterialIcons 和日志 CJK 应渲染不同字形，避免重复缺字方框');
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
      await _expectFontGlyphs(tester);
      final subtitleFinder = find.textContaining('启用层为上限');
      final subtitle = tester.widget<Text>(subtitleFinder);
      final subtitlePainter = TextPainter(
        text: TextSpan(text: subtitle.data, style: subtitle.style),
        textDirection: TextDirection.ltr,
        maxLines: 1,
      )..layout(maxWidth: tester.getSize(subtitleFinder).width);
      expect(subtitlePainter.didExceedMaxLines, isFalse, reason: '自动停止说明应完整显示在现有标题行');
      subtitlePainter.dispose();
      expect(find.text('最终输出目录'), findsOneWidget);
      expect(find.text('解压完成后显示'), findsOneWidget);
      expect(find.byKey(const ValueKey('task-0')), findsOneWidget);
      expect(tester.takeException(), isNull);
      await expectLater(find.byType(HomePage), matchesGoldenFile('goldens/$name.png'));

      tester.view.physicalSize = const Size(1164, 801);
      await tester.pumpAndSettle();
      final footer = find.textContaining('多个归档分支独立停止');
      await tester.ensureVisible(footer);
      await tester.pumpAndSettle();
      final footerBounds = tester.getRect(footer);
      expect(footerBounds.top, greaterThanOrEqualTo(0));
      expect(footerBounds.bottom, lessThanOrEqualTo(801));
      expect(footer.hitTestable(), findsOneWidget);
      expect(tester.takeException(), isNull);
    });
  }
}
