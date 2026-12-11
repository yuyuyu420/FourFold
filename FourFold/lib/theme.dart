import 'package:cupertino_ui/cupertino_ui.dart';
import 'package:material_ui/material_ui.dart';

@immutable
class AppPalette extends ThemeExtension<AppPalette> {
  const AppPalette({
    required this.background,
    required this.card,
    required this.field,
    required this.fieldHover,
    required this.border,
    required this.control,
    required this.text,
    required this.secondary,
    required this.tertiary,
    required this.accent,
    required this.accentSoft,
    required this.onAccent,
    required this.success,
    required this.warning,
    required this.danger,
    required this.shadow,
    required this.isDark,
  });

  final Color background;
  final Color card;
  final Color field;
  final Color fieldHover;
  final Color border;
  final Color control;
  final Color text;
  final Color secondary;
  final Color tertiary;
  final Color accent;
  final Color accentSoft;
  final Color onAccent;
  final Color success;
  final Color warning;
  final Color danger;
  final Color shadow;
  final bool isDark;

  static const light = AppPalette(
    background: Color(0xFFF1F2F5),
    card: Color(0xFFFFFFFF),
    field: Color(0xFFF5F6F8),
    fieldHover: Color(0xFFEFF1F4),
    border: Color(0xFFE1E4EA),
    control: Color(0xFF858B94),
    text: Color(0xFF1C1D21),
    secondary: Color(0xFF6A6F76),
    tertiary: Color(0xFF696E76),
    accent: Color(0xFF0A84FF),
    accentSoft: Color(0x140A84FF),
    onAccent: Color(0xFFFFFFFF),
    success: Color(0xFF2FA36B),
    warning: Color(0xFFE5A13A),
    danger: Color(0xFFE5484D),
    shadow: Color(0x12000000),
    isDark: false,
  );

  static const dark = AppPalette(
    background: Color(0xFF17181B),
    card: Color(0xFF212226),
    field: Color(0xFF2A2C31),
    fieldHover: Color(0xFF31343A),
    border: Color(0xFF34373D),
    control: Color(0xFF787D87),
    text: Color(0xFFF2F3F5),
    secondary: Color(0xFFA0A5AD),
    tertiary: Color(0xFF9AA0A8),
    accent: Color(0xFF4EA1FF),
    accentSoft: Color(0x244EA1FF),
    onAccent: Color(0xFF06121F),
    success: Color(0xFF4CC38A),
    warning: Color(0xFFF0B44C),
    danger: Color(0xFFFF6369),
    shadow: Color(0x66000000),
    isDark: true,
  );

  @override
  AppPalette copyWith({bool? isDark}) =>
      isDark == null || isDark == this.isDark ? this : (isDark ? AppPalette.dark : AppPalette.light);

  @override
  AppPalette lerp(ThemeExtension<AppPalette>? other, double t) {
    if (other is! AppPalette) return this;
    Color mix(Color a, Color b) => Color.lerp(a, b, t)!;
    return AppPalette(
      background: mix(background, other.background),
      card: mix(card, other.card),
      field: mix(field, other.field),
      fieldHover: mix(fieldHover, other.fieldHover),
      border: mix(border, other.border),
      control: mix(control, other.control),
      text: mix(text, other.text),
      secondary: mix(secondary, other.secondary),
      tertiary: mix(tertiary, other.tertiary),
      accent: mix(accent, other.accent),
      accentSoft: mix(accentSoft, other.accentSoft),
      onAccent: mix(onAccent, other.onAccent),
      success: mix(success, other.success),
      warning: mix(warning, other.warning),
      danger: mix(danger, other.danger),
      shadow: mix(shadow, other.shadow),
      isDark: t < 0.5 ? isDark : other.isDark,
    );
  }
}

class Metrics {
  static const double cardRadius = 14;
  static const double controlRadius = 9;
  static const double gutter = 20;
  static const double cardPadding = 20;
  static const double rowGap = 10;
  static const double controlHeight = 34;
  static const double pagePadding = 24;
}

TextTheme _texts(AppPalette p) {
  const family = 'Segoe UI Variable Text';
  const fallback = <String>['Segoe UI', 'Microsoft YaHei UI'];
  TextStyle base(double size, FontWeight weight, {Color? color, double? height, double spacing = 0}) =>
      TextStyle(
        fontFamily: family,
        fontFamilyFallback: fallback,
        fontSize: size,
        fontWeight: weight,
        color: color ?? p.text,
        height: height,
        letterSpacing: spacing,
      );
  return TextTheme(
    displaySmall: base(22, FontWeight.w600, height: 1.2, spacing: -0.3),
    titleMedium: base(15, FontWeight.w600, height: 1.3),
    bodyMedium: base(13.5, FontWeight.w400, height: 1.35),
    bodySmall: base(12, FontWeight.w400, height: 1.3, color: p.secondary),
    labelMedium: base(12.5, FontWeight.w500, height: 1.2, color: p.secondary),
  );
}

ThemeData buildTheme(AppPalette p) {
  final texts = _texts(p);
  final scheme = ColorScheme.fromSeed(
    seedColor: p.accent,
    brightness: p.isDark ? Brightness.dark : Brightness.light,
  ).copyWith(
    surface: p.card,
    onSurface: p.text,
    primary: p.accent,
    onPrimary: p.onAccent,
    outline: p.border,
  );
  return ThemeData(
    useMaterial3: true,
    brightness: p.isDark ? Brightness.dark : Brightness.light,
    colorScheme: scheme,
    scaffoldBackgroundColor: p.background,
    canvasColor: p.card,
    fontFamily: 'Segoe UI Variable Text',
    fontFamilyFallback: const ['Segoe UI', 'Microsoft YaHei UI'],
    textTheme: texts,
    splashFactory: NoSplash.splashFactory,
    highlightColor: Colors.transparent,
    hoverColor: p.fieldHover,
    visualDensity: VisualDensity.compact,
    extensions: <ThemeExtension<dynamic>>[p],
    cupertinoOverrideTheme: CupertinoThemeData(
      brightness: p.isDark ? Brightness.dark : Brightness.light,
      primaryColor: p.accent,
      barBackgroundColor: p.card,
      textTheme: CupertinoTextThemeData(
        textStyle: texts.bodyMedium!,
        navLargeTitleTextStyle: texts.displaySmall!,
      ),
    ),
    popupMenuTheme: PopupMenuThemeData(
      color: p.card,
      surfaceTintColor: Colors.transparent,
      shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(10)),
      textStyle: texts.bodyMedium,
    ),
    tooltipTheme: TooltipThemeData(
      decoration: BoxDecoration(
        color: p.isDark ? const Color(0xF22A2C31) : const Color(0xF2FFFFFF),
        borderRadius: BorderRadius.circular(7),
        border: Border.all(color: p.border),
      ),
      textStyle: texts.bodySmall!.copyWith(color: p.text),
    ),
    scrollbarTheme: ScrollbarThemeData(
      thumbColor: WidgetStatePropertyAll(p.tertiary.withValues(alpha: 0.5)),
      radius: const Radius.circular(4),
      thickness: const WidgetStatePropertyAll(6),
    ),
  );
}

extension PaletteContext on BuildContext {
  AppPalette get palette => Theme.of(this).extension<AppPalette>() ?? AppPalette.light;
  TextTheme get texts => Theme.of(this).textTheme;
}
