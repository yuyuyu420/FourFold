import 'package:material_ui/material_ui.dart';

import 'pages/home.dart';
import 'state.dart';
import 'theme.dart';
import 'win_theme.dart';

void main() {
  WidgetsFlutterBinding.ensureInitialized();
  runApp(const FourLayerApp());
}

class FourLayerApp extends StatefulWidget {
  const FourLayerApp({super.key});

  @override
  State<FourLayerApp> createState() => _FourLayerAppState();
}

class _FourLayerAppState extends State<FourLayerApp> {
  final AppState _state = AppState();
  ThemeMode _mode = ThemeMode.system;

  @override
  void initState() {
    super.initState();
    _state.init();
  }

  @override
  void dispose() {
    _state.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    return AnimatedBuilder(
      animation: _state,
      builder: (context, _) => MaterialApp(
        title: 'FourFold',
        debugShowCheckedModeBanner: false,
        themeMode: _mode,
        theme: buildTheme(AppPalette.light),
        darkTheme: buildTheme(AppPalette.dark),
        builder: (context, child) {
          final dark = Theme.of(context).brightness == Brightness.dark;
          WidgetsBinding.instance.addPostFrameCallback((_) => syncWindowChrome(dark));
          return child ?? const SizedBox.shrink();
        },
        home: HomePage(
          state: _state,
          onThemeChanged: (mode) => setState(() => _mode = mode),
        ),
      ),
    );
  }
}
