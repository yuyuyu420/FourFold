import 'package:material_ui/material_ui.dart';

import 'state.dart';
import 'theme.dart';
import 'widgets.dart';

Future<void> showVaultDialog(BuildContext context, AppState state) => showDialog<void>(
      context: context,
      barrierColor: Colors.black.withValues(alpha: 0.35),
      builder: (context) => _DialogShell(
        width: 640,
        child: _VaultBody(state: state),
      ),
    );

Future<void> showRamDialog(BuildContext context, AppState state) => showDialog<void>(
      context: context,
      barrierColor: Colors.black.withValues(alpha: 0.35),
      builder: (context) => _DialogShell(
        width: 460,
        child: _RamBody(state: state),
      ),
    );

class _DialogShell extends StatelessWidget {
  const _DialogShell({required this.width, required this.child});

  final double width;
  final Widget child;

  @override
  Widget build(BuildContext context) {
    final p = context.palette;
    return Dialog(
      backgroundColor: Colors.transparent,
      elevation: 0,
      child: Container(
        width: width,
        decoration: BoxDecoration(
          color: p.card,
          borderRadius: BorderRadius.circular(16),
          border: Border.all(color: p.border),
          boxShadow: [BoxShadow(color: Colors.black.withValues(alpha: 0.22), blurRadius: 40, offset: const Offset(0, 18))],
        ),
        padding: const EdgeInsets.all(22),
        child: child,
      ),
    );
  }
}

class _VaultBody extends StatefulWidget {
  const _VaultBody({required this.state});

  final AppState state;

  @override
  State<_VaultBody> createState() => _VaultBodyState();
}

class _VaultBodyState extends State<_VaultBody> {
  int _selected = -1;
  final _name = TextEditingController();
  final _password = TextEditingController();
  bool _show = false;

  @override
  void initState() {
    super.initState();
    if (widget.state.presets.isNotEmpty) _select(0);
  }

  @override
  void dispose() {
    _name.dispose();
    _password.dispose();
    super.dispose();
  }

  void _select(int index) {
    setState(() {
      _selected = index;
      final preset = widget.state.presets[index];
      _name.text = '${preset['Name']}';
      _password.text = '${preset['Password']}';
    });
  }

  void _add() {
    setState(() {
      widget.state.presets.add(<String, dynamic>{'Name': '新预设', 'Password': ''});
      _selected = widget.state.presets.length - 1;
      _name.text = '新预设';
      _password.text = '';
    });
  }

  void _save() {
    if (_selected < 0) return;
    setState(() {
      widget.state.presets[_selected] = <String, dynamic>{'Name': _name.text.trim(), 'Password': _password.text};
    });
    widget.state.persist();
  }

  void _delete() {
    if (_selected < 0) return;
    setState(() {
      widget.state.presets.removeAt(_selected);
      _selected = widget.state.presets.isEmpty ? -1 : 0;
      if (_selected >= 0) {
        _name.text = '${widget.state.presets[0]['Name']}';
        _password.text = '${widget.state.presets[0]['Password']}';
      } else {
        _name.clear();
        _password.clear();
      }
    });
    widget.state.persist();
  }

  @override
  Widget build(BuildContext context) {
    final p = context.palette;
    return Column(
      mainAxisSize: MainAxisSize.min,
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Row(
          children: [
            Text('密码库', style: context.texts.displaySmall!.copyWith(fontSize: 18)),
            const Spacer(),
            IconButton(
              icon: Icon(Icons.close_rounded, size: 18, color: p.tertiary),
              onPressed: () => Navigator.of(context).pop(),
            ),
          ],
        ),
        const SizedBox(height: 2),
        Text('统一管理各层密码预设，选中后可编辑', style: context.texts.bodySmall),
        const SizedBox(height: 16),
        SizedBox(
          height: 240,
          child: Row(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              Expanded(
                flex: 4,
                child: Container(
                  decoration: BoxDecoration(color: p.field, borderRadius: BorderRadius.circular(10), border: Border.all(color: p.border)),
                  child: ListView.builder(
                    padding: const EdgeInsets.symmetric(vertical: 6),
                    itemCount: widget.state.presets.length,
                    itemBuilder: (context, index) {
                      final preset = widget.state.presets[index];
                      final active = index == _selected;
                      return GestureDetector(
                        onTap: () => _select(index),
                        child: Container(
                          margin: const EdgeInsets.symmetric(horizontal: 6, vertical: 2),
                          padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 8),
                          decoration: BoxDecoration(
                            color: active ? p.accent : Colors.transparent,
                            borderRadius: BorderRadius.circular(7),
                          ),
                          child: Text(
                            '${preset['Name']}',
                            maxLines: 1,
                            overflow: TextOverflow.ellipsis,
                            style: context.texts.bodyMedium!.copyWith(color: active ? p.onAccent : p.text),
                          ),
                        ),
                      );
                    },
                  ),
                ),
              ),
              const SizedBox(width: 14),
              Expanded(
                flex: 6,
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: [
                    Text('名称', style: context.texts.labelMedium),
                    const SizedBox(height: 5),
                    MacField(controller: _name),
                    const SizedBox(height: 12),
                    Text('密码', style: context.texts.labelMedium),
                    const SizedBox(height: 5),
                    MacField(
                      controller: _password,
                      obscure: !_show,
                      trailing: IconButton(
                        padding: EdgeInsets.zero,
                        constraints: const BoxConstraints.tightFor(width: 28, height: 28),
                        icon: Icon(_show ? Icons.visibility_off_rounded : Icons.visibility_rounded, size: 16, color: p.tertiary),
                        onPressed: () => setState(() => _show = !_show),
                      ),
                    ),
                    const Spacer(),
                    Row(
                      children: [
                        MacButton(label: '新增', icon: Icons.add_rounded, onPressed: _add),
                        const SizedBox(width: 8),
                        MacButton(label: '删除', onPressed: _selected < 0 ? null : _delete),
                        const Spacer(),
                        MacButton(label: '保存', kind: ButtonKind.filled, onPressed: _selected < 0 ? null : _save),
                      ],
                    ),
                  ],
                ),
              ),
            ],
          ),
        ),
      ],
    );
  }
}

class _RamBody extends StatefulWidget {
  const _RamBody({required this.state});

  final AppState state;

  @override
  State<_RamBody> createState() => _RamBodyState();
}

class _RamBodyState extends State<_RamBody> {
  late final TextEditingController _size = TextEditingController(text: '${widget.state.ramMb}');
  String? _message;
  bool _working = false;

  @override
  void dispose() {
    _size.dispose();
    super.dispose();
  }

  Future<void> _create() async {
    setState(() {
      _working = true;
      _message = null;
    });
    final mb = int.tryParse(_size.text.trim()) ?? 0;
    final error = await widget.state.createRam(mb);
    if (!mounted) return;
    setState(() {
      _working = false;
      _message = error;
    });
  }

  Future<void> _release() async {
    setState(() {
      _working = true;
      _message = null;
    });
    final error = await widget.state.releaseRam();
    if (!mounted) return;
    setState(() {
      _working = false;
      _message = error;
    });
  }

  @override
  Widget build(BuildContext context) {
    final p = context.palette;
    return Column(
      mainAxisSize: MainAxisSize.min,
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Row(
          children: [
            Text('RAM 盘', style: context.texts.displaySmall!.copyWith(fontSize: 18)),
            const Spacer(),
            IconButton(
              icon: Icon(Icons.close_rounded, size: 18, color: p.tertiary),
              onPressed: () => Navigator.of(context).pop(),
            ),
          ],
        ),
        const SizedBox(height: 2),
        Text('自动创建，退出时释放；也可在此手动管理。', style: context.texts.bodySmall),
        const SizedBox(height: 16),
        Text('大小（MB）', style: context.texts.labelMedium),
        const SizedBox(height: 5),
        MacField(controller: _size),
        const SizedBox(height: 14),
        Row(
          children: [
            MacButton(label: _working ? '处理中…' : '创建并挂载', kind: ButtonKind.filled, onPressed: _working ? null : _create),
            const SizedBox(width: 8),
            MacButton(label: '释放 RAM 盘', onPressed: _working ? null : _release),
          ],
        ),
        const SizedBox(height: 14),
        Row(
          children: [
            StatusDot(color: widget.state.ramDrive.isEmpty ? p.tertiary : p.success),
            const SizedBox(width: 7),
            Expanded(child: Text(widget.state.ramState, style: context.texts.bodySmall)),
          ],
        ),
        if (_message != null) ...[
          const SizedBox(height: 10),
          Text(_message!, style: context.texts.bodySmall!.copyWith(color: p.danger)),
        ],
      ],
    );
  }
}
