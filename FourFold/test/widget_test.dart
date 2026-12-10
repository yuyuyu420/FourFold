import 'package:material_ui/material_ui.dart';
import 'package:flutter_test/flutter_test.dart';

import 'package:fourfold/theme.dart';
import 'package:fourfold/widgets.dart';

void main() {
  testWidgets('卡片与复选框可渲染并响应点击', (tester) async {
    var checked = false;
    await tester.pumpWidget(
      MaterialApp(
        theme: buildTheme(AppPalette.light),
        home: Scaffold(
          body: Center(
            child: SizedBox(
              width: 360,
              child: SectionCard(
                title: '文件与目录',
                child: StatefulBuilder(
                  builder: (context, setState) => MacCheck(
                    value: checked,
                    label: '最终文件放入第三层归档名文件夹',
                    onChanged: (value) => setState(() => checked = value),
                  ),
                ),
              ),
            ),
          ),
        ),
      ),
    );
    expect(find.text('文件与目录'), findsOneWidget);
    expect(find.text('最终文件放入第三层归档名文件夹'), findsOneWidget);
    await tester.tap(find.text('最终文件放入第三层归档名文件夹'));
    await tester.pumpAndSettle();
    expect(checked, isTrue);
  });

  testWidgets('深色调色板与浅色调色板都可构建', (tester) async {
    for (final palette in [AppPalette.light, AppPalette.dark]) {
      await tester.pumpWidget(MaterialApp(theme: buildTheme(palette), home: const Scaffold(body: SizedBox())));
      expect(find.byType(Scaffold), findsOneWidget);
    }
  });
}
