import 'package:material_ui/material_ui.dart';
import 'package:flutter/services.dart';

import 'theme.dart';

class SectionCard extends StatelessWidget {
  const SectionCard({
    super.key,
    required this.title,
    this.subtitle,
    this.trailing,
    required this.child,
    this.padding = Metrics.cardPadding,
  });

  final String title;
  final String? subtitle;
  final Widget? trailing;
  final Widget child;
  final double padding;

  @override
  Widget build(BuildContext context) {
    final p = context.palette;
    return Container(
      decoration: BoxDecoration(
        color: p.card,
        borderRadius: BorderRadius.circular(Metrics.cardRadius),
        border: Border.all(color: p.border),
        boxShadow: [BoxShadow(color: p.shadow, blurRadius: 18, offset: const Offset(0, 4))],
      ),
      padding: EdgeInsets.all(padding),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Row(
            crossAxisAlignment: CrossAxisAlignment.baseline,
            textBaseline: TextBaseline.alphabetic,
            children: [
              Text(title, style: context.texts.titleMedium),
              if (subtitle != null) ...[
                const SizedBox(width: 10),
                Expanded(child: Text(subtitle!, style: context.texts.bodySmall, overflow: TextOverflow.ellipsis)),
              ] else
                const Spacer(),
              ?trailing,
            ],
          ),
          const SizedBox(height: 14),
          child,
        ],
      ),
    );
  }
}

enum ButtonKind { filled, tinted, plain }

class MacButton extends StatefulWidget {
  const MacButton({
    super.key,
    required this.label,
    this.onPressed,
    this.kind = ButtonKind.tinted,
    this.icon,
    this.height = 32,
    this.expand = false,
  });

  final String label;
  final VoidCallback? onPressed;
  final ButtonKind kind;
  final IconData? icon;
  final double height;
  final bool expand;

  @override
  State<MacButton> createState() => _MacButtonState();
}

class _MacButtonState extends State<MacButton> {
  bool _hover = false;
  bool _press = false;

  @override
  Widget build(BuildContext context) {
    final p = context.palette;
    final enabled = widget.onPressed != null;
    late Color fill;
    late Color line;
    late Color fg;
    switch (widget.kind) {
      case ButtonKind.filled:
        fill = enabled ? p.accent : p.field;
        line = fill;
        fg = enabled ? p.onAccent : p.tertiary;
      case ButtonKind.tinted:
        fill = _hover && enabled ? p.fieldHover : p.field;
        line = _hover && enabled ? p.border : p.field;
        fg = enabled ? p.text : p.tertiary;
      case ButtonKind.plain:
        fill = _hover && enabled ? p.fieldHover : Colors.transparent;
        line = Colors.transparent;
        fg = enabled ? p.accent : p.tertiary;
    }
    if (_press && enabled && widget.kind == ButtonKind.filled) fill = Color.alphaBlend(Colors.black.withValues(alpha: 0.08), fill);
    final content = Row(
      mainAxisSize: widget.expand ? MainAxisSize.max : MainAxisSize.min,
      mainAxisAlignment: MainAxisAlignment.center,
      children: [
        if (widget.icon != null) ...[Icon(widget.icon, size: 15, color: fg), const SizedBox(width: 6)],
        Flexible(
          child: Text(
            widget.label,
            maxLines: 1,
            overflow: TextOverflow.ellipsis,
            style: TextStyle(
              fontFamilyFallback: const ['Segoe UI', 'Microsoft YaHei UI'],
              fontSize: 13,
              fontWeight: widget.kind == ButtonKind.filled ? FontWeight.w600 : FontWeight.w500,
              color: fg,
            ),
          ),
        ),
      ],
    );
    return MouseRegion(
      cursor: enabled ? SystemMouseCursors.click : SystemMouseCursors.basic,
      onEnter: (_) => setState(() => _hover = true),
      onExit: (_) => setState(() => _hover = false),
      child: GestureDetector(
        onTapDown: enabled ? (_) => setState(() => _press = true) : null,
        onTapCancel: () => setState(() => _press = false),
        onTapUp: enabled ? (_) { setState(() => _press = false); widget.onPressed!(); } : null,
        child: AnimatedContainer(
          duration: const Duration(milliseconds: 120),
          height: widget.height,
          padding: const EdgeInsets.symmetric(horizontal: 14),
          decoration: BoxDecoration(color: fill, borderRadius: BorderRadius.circular(Metrics.controlRadius), border: Border.all(color: line)),
          child: content,
        ),
      ),
    );
  }
}

class MacField extends StatefulWidget {
  const MacField({
    super.key,
    this.controller,
    this.value,
    this.hint,
    this.prefixIcon,
    this.trailing,
    this.onChanged,
    this.onSubmitted,
    this.obscure = false,
    this.enabled = true,
    this.height = Metrics.controlHeight,
    this.monospace = false,
  });

  final TextEditingController? controller;
  final String? value;
  final String? hint;
  final IconData? prefixIcon;
  final Widget? trailing;
  final ValueChanged<String>? onChanged;
  final ValueChanged<String>? onSubmitted;
  final bool obscure;
  final bool enabled;
  final double height;
  final bool monospace;

  @override
  State<MacField> createState() => _MacFieldState();
}

class _MacFieldState extends State<MacField> {
  bool _focus = false;

  @override
  Widget build(BuildContext context) {
    final p = context.palette;
    return Focus(
      onFocusChange: (value) => setState(() => _focus = value),
      child: Container(
        height: widget.height,
        decoration: BoxDecoration(
          color: widget.enabled ? p.field : p.field.withValues(alpha: 0.5),
          borderRadius: BorderRadius.circular(Metrics.controlRadius),
          border: Border.all(color: _focus ? p.accent : Colors.transparent, width: _focus ? 1.4 : 1),
        ),
        padding: const EdgeInsets.only(left: 10, right: 6),
        child: Row(
          children: [
            if (widget.prefixIcon != null) ...[
              Icon(widget.prefixIcon, size: 14, color: p.tertiary),
              const SizedBox(width: 8),
            ],
            Expanded(
              child: widget.controller == null
                  ? Align(
                      alignment: Alignment.centerLeft,
                      child: Text(
                        (widget.value ?? '').isEmpty ? (widget.hint ?? '') : widget.value!,
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                        style: context.texts.bodyMedium!.copyWith(
                          color: (widget.value ?? '').isEmpty ? p.tertiary : p.text,
                          fontFamily: widget.monospace ? 'Cascadia Mono' : null,
                          fontFamilyFallback: widget.monospace ? const ['Consolas', 'Microsoft YaHei UI'] : null,
                          fontSize: widget.monospace ? 12.5 : null,
                        ),
                      ),
                    )
                  : TextField(
                      controller: widget.controller,
                      enabled: widget.enabled,
                      obscureText: widget.obscure,
                      onChanged: widget.onChanged,
                      onSubmitted: widget.onSubmitted,
                      cursorColor: p.accent,
                      cursorWidth: 1.6,
                      style: context.texts.bodyMedium!.copyWith(
                        fontFamily: widget.monospace ? 'Cascadia Mono' : null,
                        fontFamilyFallback: widget.monospace ? const ['Consolas', 'Microsoft YaHei UI'] : null,
                        fontSize: widget.monospace ? 12.5 : null,
                      ),
                      decoration: InputDecoration(
                        isDense: true,
                        border: InputBorder.none,
                        hintText: widget.hint,
                        hintStyle: context.texts.bodyMedium!.copyWith(color: p.tertiary),
                        contentPadding: EdgeInsets.zero,
                      ),
                    ),
            ),
            if (widget.trailing != null) widget.trailing!,
          ],
        ),
      ),
    );
  }
}

class MacCheck extends StatefulWidget {
  const MacCheck({super.key, required this.value, required this.label, this.onChanged, this.dense = false});

  final bool value;
  final String label;
  final ValueChanged<bool>? onChanged;
  final bool dense;

  @override
  State<MacCheck> createState() => _MacCheckState();
}

class _MacCheckState extends State<MacCheck> {
  bool _hover = false;

  @override
  Widget build(BuildContext context) {
    final p = context.palette;
    final enabled = widget.onChanged != null;
    return MouseRegion(
      cursor: enabled ? SystemMouseCursors.click : SystemMouseCursors.basic,
      onEnter: (_) => setState(() => _hover = true),
      onExit: (_) => setState(() => _hover = false),
      child: GestureDetector(
        behavior: HitTestBehavior.opaque,
        onTap: enabled ? () => widget.onChanged!(!widget.value) : null,
        child: Row(
          mainAxisSize: MainAxisSize.min,
          children: [
            AnimatedContainer(
              duration: const Duration(milliseconds: 120),
              width: 16,
              height: 16,
              decoration: BoxDecoration(
                color: widget.value ? p.accent : (_hover && enabled ? p.fieldHover : p.field),
                borderRadius: BorderRadius.circular(4.5),
                border: Border.all(color: widget.value ? p.accent : p.control, width: 1.2),
              ),
              child: widget.value
                  ? Icon(Icons.check_rounded, size: 12, color: p.onAccent)
                  : null,
            ),
            const SizedBox(width: 8),
            Flexible(
              child: Text(
                widget.label,
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: context.texts.bodyMedium!.copyWith(
                  color: enabled ? p.text : p.tertiary,
                  fontSize: widget.dense ? 13 : null,
                ),
              ),
            ),
          ],
        ),
      ),
    );
  }
}

class MacSwitch extends StatelessWidget {
  const MacSwitch({super.key, required this.value, this.onChanged});

  final bool value;
  final ValueChanged<bool>? onChanged;

  @override
  Widget build(BuildContext context) {
    final p = context.palette;
    return GestureDetector(
      onTap: onChanged == null ? null : () => onChanged!(!value),
      child: MouseRegion(
        cursor: onChanged == null ? SystemMouseCursors.basic : SystemMouseCursors.click,
        child: AnimatedContainer(
          duration: const Duration(milliseconds: 160),
          curve: Curves.easeOut,
          width: 38,
          height: 22,
          padding: const EdgeInsets.all(2),
          decoration: BoxDecoration(
            color: value ? p.accent : (p.isDark ? const Color(0xFF3A3D43) : const Color(0xFFD5D8DE)),
            borderRadius: BorderRadius.circular(11),
          ),
          child: AnimatedAlign(
            duration: const Duration(milliseconds: 160),
            curve: Curves.easeOut,
            alignment: value ? Alignment.centerRight : Alignment.centerLeft,
            child: Container(
              width: 18,
              height: 18,
              decoration: BoxDecoration(
                color: Colors.white,
                borderRadius: BorderRadius.circular(9),
                boxShadow: const [BoxShadow(color: Color(0x33000000), blurRadius: 3, offset: Offset(0, 1))],
              ),
            ),
          ),
        ),
      ),
    );
  }
}

class MacSelect<T> extends StatelessWidget {
  const MacSelect({
    super.key,
    required this.value,
    required this.items,
    required this.onChanged,
    this.height = Metrics.controlHeight,
    this.expand = true,
  });

  final T value;
  final Map<T, String> items;
  final ValueChanged<T>? onChanged;
  final double height;
  final bool expand;

  @override
  Widget build(BuildContext context) {
    final p = context.palette;
    return PopupMenuButton<T>(
      enabled: onChanged != null,
      initialValue: value,
      onSelected: onChanged,
      tooltip: '',
      position: PopupMenuPosition.under,
      itemBuilder: (context) => items.entries
          .map((entry) => PopupMenuItem<T>(
                value: entry.key,
                height: 34,
                child: Row(
                  children: [
                    SizedBox(width: 18, child: entry.key == value ? Icon(Icons.check_rounded, size: 14, color: p.accent) : null),
                    Text(entry.value, style: context.texts.bodyMedium),
                  ],
                ),
              ))
          .toList(),
      child: Container(
        height: height,
        constraints: BoxConstraints(minWidth: expand ? 0 : 64),
        decoration: BoxDecoration(
          color: p.field,
          borderRadius: BorderRadius.circular(Metrics.controlRadius),
          border: Border.all(color: Colors.transparent),
        ),
        padding: const EdgeInsets.only(left: 10, right: 8),
        child: Row(
          mainAxisSize: expand ? MainAxisSize.max : MainAxisSize.min,
          children: [
            Expanded(
              child: Text(items[value] ?? '', maxLines: 1, overflow: TextOverflow.ellipsis, style: context.texts.bodyMedium),
            ),
            Icon(Icons.unfold_more_rounded, size: 14, color: p.tertiary),
          ],
        ),
      ),
    );
  }
}

class MacProgress extends StatelessWidget {
  const MacProgress({super.key, required this.value, this.height = 6,
    this.indeterminate = false, this.semanticsLabel});

  final double? value;
  final bool indeterminate;
  final String? semanticsLabel;
  final double height;

  @override
  Widget build(BuildContext context) {
    final p = context.palette;
    if (indeterminate) {
      return ClipRRect(
        borderRadius: BorderRadius.circular(height / 2),
        child: LinearProgressIndicator(
          minHeight: height, backgroundColor: p.control, color: p.accent,
          semanticsLabel: semanticsLabel,
        ),
      );
    }
    return Semantics(
      label: semanticsLabel,
      child: ClipRRect(
      borderRadius: BorderRadius.circular(height / 2),
      child: Stack(
        children: [
          Container(height: height, color: p.control),
          LayoutBuilder(
            builder: (context, constraints) => AnimatedContainer(
              duration: const Duration(milliseconds: 240),
              curve: Curves.easeOut,
              height: height,
              width: constraints.maxWidth * (value ?? 0).clamp(0, 1),
              decoration: BoxDecoration(
                color: p.accent,
                borderRadius: BorderRadius.circular(height / 2),
              ),
            ),
          ),
        ],
      ),
    ),
    );
  }
}

class StatusDot extends StatelessWidget {
  const StatusDot({super.key, required this.color, this.size = 7});

  final Color color;
  final double size;

  @override
  Widget build(BuildContext context) => Container(
        width: size,
        height: size,
        decoration: BoxDecoration(color: color, shape: BoxShape.circle),
      );
}

class FormRow extends StatelessWidget {
  const FormRow({super.key, required this.label, required this.child, this.width = 84});

  final String label;
  final Widget child;
  final double width;

  @override
  Widget build(BuildContext context) => Row(
        crossAxisAlignment: CrossAxisAlignment.center,
        children: [
          SizedBox(width: width, child: Text(label, style: context.texts.labelMedium)),
          Expanded(child: child),
        ],
      );
}

class DividerLine extends StatelessWidget {
  const DividerLine({super.key, this.vertical = 14});
  final double vertical;

  @override
  Widget build(BuildContext context) => Padding(
        padding: EdgeInsets.symmetric(vertical: vertical),
        child: Container(height: 1, color: context.palette.border),
      );
}

void copyToClipboard(String text) => Clipboard.setData(ClipboardData(text: text));
