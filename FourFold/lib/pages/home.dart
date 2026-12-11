import 'dart:io';

import 'package:material_ui/material_ui.dart';

import '../dialogs.dart';
import '../ffi/core.dart';
import '../state.dart';
import '../theme.dart';
import '../widgets.dart';

class HomePage extends StatefulWidget {
  const HomePage({super.key, required this.state, required this.onThemeChanged, this.pathPicker});

  final Future<Map<String, dynamic>> Function(String kind, String initial)? pathPicker;
  final AppState state;
  final ValueChanged<ThemeMode> onThemeChanged;

  @override
  State<HomePage> createState() => _HomePageState();
}

class _HomePageState extends State<HomePage> {
  final _scroll = ScrollController();
  final Map<int, TextEditingController> _passwords = {};

  AppState get s => widget.state;

  @override
  void dispose() {
    for (final controller in _passwords.values) {
      controller.dispose();
    }
    _scroll.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final p = context.palette;
    return Scaffold(
      backgroundColor: p.background,
      body: SafeArea(
        child: Scrollbar(
          controller: _scroll,
          child: SingleChildScrollView(
            controller: _scroll,
            padding: const EdgeInsets.fromLTRB(Metrics.pagePadding, 18, Metrics.pagePadding, Metrics.pagePadding),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                _header(context),
                const SizedBox(height: 18),
                LayoutBuilder(builder: (context, constraints) {
                  final wide = constraints.maxWidth >= 900;
                  final left = _leftColumn(context);
                  final right = _rightColumn(context);
                  if (!wide) {
                    return Column(children: [left, const SizedBox(height: Metrics.gutter), right]);
                  }
                  return Row(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      Expanded(flex: 54, child: left),
                      const SizedBox(width: Metrics.gutter),
                      Expanded(flex: 46, child: right),
                    ],
                  );
                }),
              ],
            ),
          ),
        ),
      ),
    );
  }

  Widget _header(BuildContext context) {
    final p = context.palette;
    return Row(
      children: [
        Container(
          width: 46,
          height: 46,
          decoration: BoxDecoration(
            borderRadius: BorderRadius.circular(12),
            boxShadow: [BoxShadow(color: p.accent.withValues(alpha: 0.26), blurRadius: 16, offset: const Offset(0, 6))],
          ),
          child: ClipRRect(
            borderRadius: BorderRadius.circular(12),
            child: Image.asset('assets/logo-mark.png', width: 46, height: 46, filterQuality: FilterQuality.high),
          ),
        ),
        const SizedBox(width: 14),
        Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          mainAxisSize: MainAxisSize.min,
          children: [
            Text('FourFold', style: context.texts.displaySmall!.copyWith(letterSpacing: -0.4)),
            const SizedBox(height: 2),
            Text('多层归档 · 一键解开 · 自动识别 Paranoia / PEA / ZIP / 7z', style: context.texts.bodySmall),
          ],
        ),
        const Spacer(),
        _appearanceButton(context),
        const SizedBox(width: 8),
        MacButton(
          label: '密码库…',
          icon: Icons.key_rounded,
          onPressed: () => showVaultDialog(context, s),
        ),
      ],
    );
  }

  Widget _appearanceButton(BuildContext context) {
    final p = context.palette;
    return PopupMenuButton<ThemeMode>(
      tooltip: '外观',
      position: PopupMenuPosition.under,
      onSelected: widget.onThemeChanged,
      itemBuilder: (context) => const [
        PopupMenuItem(value: ThemeMode.system, height: 34, child: Text('跟随系统')),
        PopupMenuItem(value: ThemeMode.light, height: 34, child: Text('浅色')),
        PopupMenuItem(value: ThemeMode.dark, height: 34, child: Text('深色')),
      ],
      child: Container(
        width: 34,
        height: 34,
        decoration: BoxDecoration(color: p.field, borderRadius: BorderRadius.circular(Metrics.controlRadius)),
        child: Icon(Icons.brightness_6_rounded, size: 17, color: p.secondary),
      ),
    );
  }

  Widget _leftColumn(BuildContext context) => Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          _filesCard(context),
          const SizedBox(height: Metrics.gutter),
          _layersCard(context),
        ],
      );

  Widget _rightColumn(BuildContext context) => Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          _runCard(context),
          const SizedBox(height: Metrics.gutter),
          _tasksCard(context),
          const SizedBox(height: Metrics.gutter),
          _logCard(context),
        ],
      );

  Widget _filesCard(BuildContext context) {
    final p = context.palette;
    return SectionCard(
      title: '文件与目录',
      subtitle: '外层文件支持多选，也可拖入',
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          FormRow(
            label: '外层文件',
            child: MacField(
              value: s.inputText,
              hint: '选择 .enc / .zip / .7z 等外层文件',
              prefixIcon: Icons.insert_drive_file_outlined,
              trailing: MacButton(label: '选择…', height: 26, onPressed: _pickInput),
            ),
          ),
          const SizedBox(height: Metrics.rowGap),
          FormRow(
            label: '解压到',
            child: MacField(
              value: s.output,
              hint: '选择输出文件夹',
              prefixIcon: Icons.folder_outlined,
              trailing: !s.busy && !s.automaticOutput
                  ? Row(mainAxisSize: MainAxisSize.min, children: [
                      Tooltip(
                        message: '恢复自动：跟随输入文件所在文件夹',
                        child: MacButton(label: '同级', height: 26, onPressed: () => setState(() => s.setOutput(''))),
                      ),
                      const SizedBox(width: 6),
                      MacButton(label: '选择…', height: 26, onPressed: _pickOutput),
                    ])
                  : MacButton(label: '选择…', height: 26, onPressed: _pickOutput),
            ),
          ),
          const SizedBox(height: 10),
          Row(
            children: [
              MacSwitch(value: s.folderPerArchive, onChanged: (v) => setState(() => s.setFolderPerArchive(v))),
              const SizedBox(width: 10),
              Tooltip(
                message: '按各分支实际处理层数取倒数第二层归档名；四层取第三层、六层取第五层、八层取第七层；提前停止按实际层数，仅一层用该层名。',
                child: Text('按倒数第二层归档名建文件夹', style: context.texts.bodyMedium),
              ),
              const SizedBox(width: 10),
              Expanded(
                child: Text(
                  s.folderPerArchive ? '输出目录 / 倒数第二层归档名 / …' : '关闭后直接放进输出目录',
                  style: context.texts.bodySmall?.copyWith(color: p.tertiary),
                  overflow: TextOverflow.ellipsis,
                ),
              ),
            ],
          ),
          const DividerLine(),
          FormRow(
            label: '临时目录',
            child: MacField(
              controller: _tempController(context),
              hint: s.temp.trim().isNotEmpty
                  ? null
                  : s.output.isEmpty ? '留空使用输出文件夹' : '留空使用输出文件夹：${s.output}',
              onChanged: (v) => s.setTemp(v),
              monospace: true,
              trailing: MacButton(label: '选择…', height: 26, onPressed: _pickTemp),
            ),
          ),
          const SizedBox(height: Metrics.rowGap),
          Row(
            children: [
              MacSwitch(value: s.useRam, onChanged: (v) => setState(() => s.setUseRam(v))),
              const SizedBox(width: 10),
              Text('使用 RAM 盘', style: context.texts.bodyMedium),
              const SizedBox(width: 10),
              Expanded(
                child: Text(s.ramState, style: context.texts.bodySmall?.copyWith(color: p.tertiary), overflow: TextOverflow.ellipsis),
              ),
              MacButton(label: 'RAM 盘…', height: 28, onPressed: () => showRamDialog(context, s)),
            ],
          ),
        ],
      ),
    );
  }

  TextEditingController? _tempCache;
  TextEditingController _tempController(BuildContext context) {
    _tempCache ??= TextEditingController(text: s.temp);
    if (_tempCache!.text != s.temp && !_tempCache!.selection.isValid) _tempCache!.text = s.temp;
    return _tempCache!;
  }

  Widget _layersCard(BuildContext context) {
    final p = context.palette;
    return SectionCard(
      title: '解压层设置',
      subtitle: '启用层为上限 · 自动识别 · 内容自动停止',
      child: Column(
        children: [
          Padding(
            padding: const EdgeInsets.only(bottom: 8, left: 2, right: 2),
            child: Row(
              children: [
                SizedBox(width: 96, child: Text('启用层', style: context.texts.bodySmall)),
                const SizedBox(width: 10),
                SizedBox(width: 132, child: Text('解压引擎', style: context.texts.bodySmall)),
                const SizedBox(width: 10),
                Expanded(child: Text('密码 / 预设', style: context.texts.bodySmall)),
              ],
            ),
          ),
          for (var i = 0; i < 8; i++) _layerRow(context, i, p),
          Padding(
            padding: const EdgeInsets.only(top: 8, left: 2, right: 2),
            child: Text(
              '只处理当前解压根目录的外包装；遇到内容目录即停止，内部素材 ZIP 保留。'
              '多个归档分支独立停止，保留各分支的完整目录树。',
              style: context.texts.bodySmall?.copyWith(color: p.tertiary),
            ),
          ),
        ],
      ),
    );
  }

  Widget _layerRow(BuildContext context, int index, AppPalette p) {
    final layer = s.layers[index];
    return Padding(
      padding: const EdgeInsets.symmetric(vertical: 3),
      child: Row(
        children: [
          SizedBox(
            width: 96,
            child: MacCheck(
              value: layer.enabled,
              label: '第 ${index + 1} 层',
              onChanged: (v) => setState(() => s.setLayerEnabled(index, v)),
            ),
          ),
          const SizedBox(width: 10),
          SizedBox(
            width: 132,
            child: MacSelect<int>(
              value: layer.engine,
              items: AppState.engineLabels,
              onChanged: (v) => setState(() => s.setLayerEngine(index, v)),
            ),
          ),
          const SizedBox(width: 10),
          Expanded(child: _passwordField(context, index)),
        ],
      ),
    );
  }

  Widget _passwordField(BuildContext context, int index) {
    final p = context.palette;
    final layer = s.layers[index];
    final controller = _passwords.putIfAbsent(
      index,
      () => TextEditingController(text: layer.password)..selection = TextSelection.collapsed(offset: layer.password.length),
    );
    return MacField(
      controller: controller,
      hint: '密码或留空',
      obscure: true,
      onChanged: (v) => s.setLayerPassword(index, v),
      onSubmitted: (_) => s.commitLayers(),
      trailing: s.presets.isEmpty
          ? null
          : PopupMenuButton<String>(
              tooltip: '选择预设',
              position: PopupMenuPosition.under,
              icon: Icon(Icons.expand_more_rounded, size: 16, color: p.tertiary),
              padding: EdgeInsets.zero,
              itemBuilder: (context) => s.presets
                  .map((preset) => PopupMenuItem<String>(
                        value: '${preset['Password']}',
                        height: 34,
                        child: Text('${preset['Name']}', style: context.texts.bodyMedium),
                      ))
                  .toList(),
              onSelected: (value) => setState(() {
                controller.text = value;
                controller.selection = TextSelection.collapsed(offset: value.length);
                s.setLayerPassword(index, value);
                s.commitLayers();
              }),
            ),
    );
  }

  Widget _runCard(BuildContext context) {
    final p = context.palette;
    return SectionCard(
      title: '运行设置',
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Row(
            children: [
              MacSwitch(value: s.deleteOuter, onChanged: (v) => setState(() => s.setDeleteOuter(v))),
              const SizedBox(width: 10),
              Text('成功后删除最外层原文件', style: context.texts.bodyMedium),
              const SizedBox(width: 10),
              Expanded(
                child: Text(
                  s.deleteOuter ? '成功后删除原 .enc' : '保留原文件',
                  style: context.texts.bodySmall?.copyWith(color: p.tertiary),
                  overflow: TextOverflow.ellipsis,
                ),
              ),
              Text('同时解压', style: context.texts.bodySmall),
              const SizedBox(width: 8),
              SizedBox(
                width: 64,
                child: MacSelect<int>(
                  value: s.parallel,
                  items: AppState.parallelOptions,
                  onChanged: (v) => setState(() => s.setParallel(v)),
                ),
              ),
            ],
          ),
          const SizedBox(height: 14),
          MacButton(
            label: s.busy ? '正在解压…' : '开始解压',
            kind: ButtonKind.filled,
            height: 40,
            expand: true,
            icon: s.busy ? null : Icons.play_arrow_rounded,
            onPressed: s.busy ? null : s.start,
          ),
          const SizedBox(height: 12),
          Row(
            children: [
              StatusDot(color: s.busy ? p.accent : (s.status.startsWith('失败') ? p.danger : p.success)),
              const SizedBox(width: 7),
              Expanded(child: Text(s.status, style: context.texts.bodySmall, maxLines: 1, overflow: TextOverflow.ellipsis)),
            ],
          ),
          const SizedBox(height: 8),
          Row(
            children: [
              Expanded(
                child: Tooltip(
                  message: s.stageContextText,
                  child: Text(s.stageContextText, key: const ValueKey('work-phase'),
                    style: context.texts.bodySmall, maxLines: 1, overflow: TextOverflow.ellipsis),
                ),
              ),
              const SizedBox(width: 8),
              Text(s.phasePercentText, key: const ValueKey('work-percent'),
                style: context.texts.bodySmall?.copyWith(fontFeatures: const [FontFeature.tabularFigures()])),
            ],
          ),
          const SizedBox(height: 6),
          MacProgress(
            key: ValueKey('work-bar-${s.activeWork?.index}-${s.activeWork?.operation}'),
            value: s.progressValue,
            indeterminate: s.busy && s.hasWorkProgress && s.progressValue == null,
            semanticsLabel: '${s.stageContextText}，${s.phasePercentText}',
          ),
          const SizedBox(height: 6),
          Wrap(
            alignment: WrapAlignment.spaceBetween,
            spacing: 12,
            runSpacing: 4,
            children: [
              Text(s.filesText, key: const ValueKey('work-tasks'),
                style: context.texts.bodySmall?.copyWith(color: p.tertiary)),
              Text(s.workAmountText, key: const ValueKey('work-amount'),
                style: context.texts.bodySmall?.copyWith(color: p.tertiary)),
            ],
          ),
          const SizedBox(height: 4),
          Text(s.workSpeedText, key: const ValueKey('work-speed'),
            style: context.texts.bodySmall?.copyWith(color: p.accent,
              fontFeatures: const [FontFeature.tabularFigures()]),
            maxLines: 2, overflow: TextOverflow.ellipsis),
        ],
      ),
    );
  }

  Widget _tasksCard(BuildContext context) {
    final p = context.palette;
    final rows = s.taskList;
    final pathStyle = context.texts.bodySmall?.copyWith(
      fontFamily: 'Cascadia Mono',
      fontFamilyFallback: const ['Consolas', 'Microsoft YaHei UI'],
      fontSize: 11.5,
    );
    return SectionCard(
      title: '任务列表',
      subtitle: '状态、源文件与最终输出目录',
      child: Column(
        children: [
          Row(
            children: [
              SizedBox(width: 88, child: Text('状态', style: context.texts.bodySmall)),
              Expanded(child: Text('外层文件', style: context.texts.bodySmall)),
            ],
          ),
          const DividerLine(vertical: 8),
          if (rows.isEmpty)
            Padding(
              padding: const EdgeInsets.symmetric(vertical: 18),
              child: Text('还没有任务', style: context.texts.bodySmall?.copyWith(color: p.tertiary)),
            )
          else
            ConstrainedBox(
              constraints: const BoxConstraints(maxHeight: 252),
              child: ListView.separated(
                shrinkWrap: true,
                itemCount: rows.length,
                separatorBuilder: (_, _) => Container(height: 1, color: p.border.withValues(alpha: 0.6)),
                itemBuilder: (context, index) {
                  final row = rows[index];
                  final active = row.state.contains('解压') || row.state.contains('准备');
                  final color = row.failed ? p.danger : (active ? p.warning : p.success);
                  return Padding(
                    key: ValueKey('task-${row.index}'),
                    padding: const EdgeInsets.symmetric(vertical: 7),
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.stretch,
                      children: [
                        Row(
                          children: [
                            SizedBox(
                              width: 88,
                              child: Row(
                                children: [
                                  StatusDot(color: color),
                                  const SizedBox(width: 6),
                                  Flexible(child: Text(row.state, style: context.texts.bodySmall?.copyWith(color: row.failed ? p.danger : (active ? p.text : p.secondary)), maxLines: 1, overflow: TextOverflow.ellipsis)),
                                ],
                              ),
                            ),
                            Expanded(
                              child: Tooltip(
                                message: s.displayPath(row.file),
                                child: Text(
                                  row.file.isEmpty ? '未收到源文件' : s.displayPath(row.file),
                                  style: pathStyle,
                                  maxLines: 1,
                                  overflow: TextOverflow.ellipsis,
                                ),
                              ),
                            ),
                          ],
                        ),
                        Padding(
                          padding: const EdgeInsets.only(left: 88, top: 6),
                          child: Column(
                            crossAxisAlignment: CrossAxisAlignment.stretch,
                            children: [
                              Text('最终输出目录', style: context.texts.bodySmall?.copyWith(color: p.tertiary)),
                              if (row.outputs.isEmpty)
                                Padding(
                                  padding: const EdgeInsets.only(top: 4),
                                  child: Text(
                                    row.failed ? '未生成输出目录' : (row.state == '完成' ? '原生未返回输出目录' : '解压完成后显示'),
                                    style: context.texts.bodySmall?.copyWith(color: p.tertiary),
                                  ),
                                )
                              else
                                for (var i = 0; i < row.outputs.length; i++)
                                  Padding(
                                    padding: const EdgeInsets.only(top: 4),
                                    child: Row(
                                      children: [
                                        Expanded(
                                          child: Tooltip(
                                            message: s.displayPath(row.outputs[i]),
                                            child: Text(
                                              s.displayPath(row.outputs[i]),
                                              key: ValueKey('task-output-${row.index}-$i'),
                                              style: pathStyle,
                                              maxLines: 1,
                                              overflow: TextOverflow.ellipsis,
                                            ),
                                          ),
                                        ),
                                        const SizedBox(width: 8),
                                        MacButton(
                                          key: ValueKey('task-open-${row.index}-$i'),
                                          label: '打开',
                                          icon: Icons.folder_open_rounded,
                                          kind: ButtonKind.plain,
                                          height: 26,
                                          onPressed: () => s.openPath(row.outputs[i]),
                                        ),
                                      ],
                                    ),
                                  ),
                            ],
                          ),
                        ),
                      ],
                    ),
                  );
                },
              ),
            ),
        ],
      ),
    );
  }

  Widget _logCard(BuildContext context) {
    final p = context.palette;
    return SectionCard(
      title: '运行日志',
      trailing: Row(
        mainAxisSize: MainAxisSize.min,
        children: [
          MacButton(label: '打开输出目录', height: 28, onPressed: s.outputToOpen.isEmpty ? null : () => s.openPath(s.outputToOpen)),
          const SizedBox(width: 8),
          MacButton(label: '导出日志…', height: 28, onPressed: _exportLog),
        ],
      ),
      child: Container(
        height: 208,
        decoration: BoxDecoration(color: p.field, borderRadius: BorderRadius.circular(10), border: Border.all(color: p.border)),
        padding: const EdgeInsets.fromLTRB(12, 10, 8, 10),
        child: Scrollbar(
          child: ListView.builder(
            reverse: true,
            itemCount: s.logs.length,
            itemBuilder: (context, index) {
              final line = s.logs[s.logs.length - 1 - index];
              return Padding(
                padding: const EdgeInsets.only(bottom: 2),
                child: SelectableText(
                  line,
                  style: TextStyle(
                    fontFamily: 'Cascadia Mono',
                    fontFamilyFallback: const ['Consolas', 'Microsoft YaHei UI'],
                    fontSize: 11.5,
                    height: 1.45,
                    color: p.secondary,
                  ),
                ),
              );
            },
          ),
        ),
      ),
    );
  }

  Future<void> _pickInput() async {
    final initial = s.input.isEmpty ? '' : File(s.input).parent.path;
    final result = await (widget.pathPicker?.call('files', initial) ??
        pickPathAsync('files', initial: initial));
    if (!mounted) return;
    final error = result['error'];
    if (error != null) {
      setState(() => s.log('打开文件对话框失败：$error'));
      return;
    }
    final paths = result['paths'];
    final single = result['path'];
    final selected = paths is List
        ? paths.whereType<String>().where((path) => path.isNotEmpty).toList()
        : single is String && single.isNotEmpty ? [single] : <String>[];
    if (selected.isEmpty) return;
    setState(() => s.setInputs(selected));
  }

  Future<void> _pickOutput() async {
    final result = await pickPathAsync('folder', initial: s.output);
    final error = result['error'];
    if (error != null) {
      setState(() => s.log('打开文件夹对话框失败：$error'));
      return;
    }
    final path = result['path'];
    if (path is! String || path.isEmpty) return;
    setState(() => s.setOutput(path));
  }

  Future<void> _pickTemp() async {
    final result = await pickPathAsync('folder', initial: s.effectiveTemp);
    final error = result['error'];
    if (error != null) {
      setState(() => s.log('打开文件夹对话框失败：$error'));
      return;
    }
    final path = result['path'];
    if (path is! String || path.isEmpty) return;
    setState(() {
      s.setTemp(path);
      _tempCache?.text = path;
    });
  }

  Future<void> _exportLog() async {
    try {
      final stamp = DateTime.now()
          .toIso8601String()
          .replaceAll(':', '')
          .replaceAll('-', '')
          .split('.')
          .first;
      final result = await pickPathAsync(
        'save',
        initial: s.output,
        suggested: 'FourFold-log-$stamp.txt',
      );
      if (!mounted) return;
      final error = result['error'];
      if (error != null) {
        s.log('打开保存对话框失败：$error');
        return;
      }
      final location = result['path'];
      if (location is! String || location.isEmpty) return;
      await s.exportLog(location);
    } catch (error) {
      if (mounted) s.log('导出日志失败：$error');
    }
  }
}
