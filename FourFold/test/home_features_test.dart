import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import 'package:fourfold/pages/home.dart';
import 'package:fourfold/state.dart';
import 'package:fourfold/theme.dart';
import 'package:fourfold/widgets.dart';

void main() {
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
    expect(find.text('最终文件放入第三层归档名文件夹'), findsOneWidget);
    expect(find.text('成功后删除最外层原文件'), findsOneWidget);
    expect(find.text('1 / 3 文件'), findsOneWidget);
    expect(find.textContaining('已解密 1.4 GB'), findsOneWidget);
    expect(find.textContaining('96.0 MB/s'), findsOneWidget);

    state.setFolderPerArchive(false);
    state.setDeleteOuter(true);
    await tester.pumpAndSettle();
    expect(find.text('关闭后直接放进输出目录'), findsOneWidget);
    expect(find.text('成功后删除原 .enc'), findsOneWidget);
  });
}
