import 'dart:async';
import 'dart:io';

import 'package:flutter/foundation.dart';

import 'diagnostics.dart';
import 'ffi/core.dart';

class LayerRow {
  LayerRow({
    required this.enabled,
    required this.engine,
    required this.password,
  });
  bool enabled;
  int engine;
  String password;
}

class TaskRow {
  TaskRow({required this.index, required this.file});
  final int index;
  String file;
  final List<String> outputs = [];
  bool _hasStructuredOutputs = false;
  bool get failed => state.contains('失败') || state.contains('错误');
  String state = '等待中';
  String detail = '';
  DateTime updated = DateTime.now();
}

class WorkProgress {
  WorkProgress({
    required this.index,
    required this.layer,
    required this.operation,
    required this.phase,
    required this.unit,
    required this.completed,
    required this.total,
    required this.readBytes,
    required this.writtenBytes,
    required this.elapsedMs,
    required this.finished,
    required this.attempt,
    required this.sequence,
    required this.receivedAt,
    required this.unitRate,
    required this.readRate,
    required this.writeRate,
  });

  final int index;
  final int? layer;
  final int operation;
  final String phase;
  final String unit;
  final int completed;
  final int? total;
  final int? readBytes;
  final int? writtenBytes;
  final int elapsedMs;
  final bool finished;
  final int attempt;
  final int sequence;
  final DateTime receivedAt;
  final double unitRate;
  final double? readRate;
  final double? writeRate;

  double? get fraction => total == null
      ? null
      : total == 0
      ? (finished ? 1 : 0)
      : (completed / total!).clamp(0, 1);

  String get phaseName => switch (phase) {
    'prepare' => '准备',
    'decrypt' => '解密',
    'extract' => '解压',
    'scan' => '扫描后续归档',
    'publish' => '整理输出',
    _ => phase,
  };
}

class AppState extends ChangeNotifier {
  AppState()
    : core = CoreFfi.open(),
      _configDirectory = null,
      _now = DateTime.now;

  /// 给 golden / widget 测试用的离线状态：不连 Rust 核心，不读写真实设置。
  AppState.preview({
    Map<String, dynamic>? settings,
    String? configDirectory,
    DateTime Function()? now,
  }) : core = null,
       _configDirectory = configDirectory,
       _now = now ?? DateTime.now {
    if (settings != null) {
      applySettings(settings);
      return;
    }
    _outputPath = r'D:\输出';
    input = r'D:\下载\12-2-4919.mp4.enc';
    temp = r'D:\缓存';
    presets = [
      {'Name': '爱坤', 'Password': '爱坤'},
      {'Name': 'ikun', 'Password': 'ikun'},
    ];
    layers[0].password = 'ikun';
    layers[1].password = '爱坤';
    logs.addAll([
      '[09:07:50] 就绪。解压引擎已内置在程序中。',
      '[09:07:52] 开始解压：D:\\下载\\12-2-4919.mp4.enc',
      '[09:07:53] Paranoia 解密耗时 1.16 s',
      '[09:07:54] 已修复 ZIP 尾部注释长度 10325 → 0',
      '[09:07:56] 第 1 层耗时 4.31 s',
    ]);
    tasks[0] = TaskRow(index: 0, file: r'D:\下载\12-2-4919.mp4.enc')
      ..state = '解压中'
      ..detail = r'D:\下载\12-2-4919.mp4.enc';
    status = '正在解压：第 2 层';
    progress = 0.46;
    filesDone = 1;
    filesTotal = 3;
    bytesDone = 1421 * 1024 * 1024;
    speed = 96 * 1024 * 1024;
    busy = true;
    _applyWorkProgress({
      'index': 0,
      'layer': 2,
      'operation': 1,
      'phase': 'extract',
      'unit': 'percent',
      'completed': 46,
      'total': 100,
      'read_bytes': 48 * 1024 * 1024,
      'written_bytes': 96 * 1024 * 1024,
      'elapsed_ms': 1000,
      'finished': false,
    });
  }

  final CoreFfi? core;
  final String? _configDirectory;
  final DateTime Function() _now;

  String settingsPath = '';
  String _outputPath = '';
  String get output => _outputPath.isNotEmpty
      ? _outputPath
      : input.isEmpty
      ? ''
      : File(input).parent.path;
  bool get automaticOutput => _outputPath.isEmpty;
  final List<String> outputPaths = [];
  String get outputToOpen {
    if (outputPaths.isEmpty) return output;
    if (outputPaths.length == 1) return outputPaths.single;
    var common = Directory(
      outputPaths.first,
    ).path.replaceAll('/', Platform.pathSeparator);
    for (final path in outputPaths.skip(1)) {
      final normalized = path
          .replaceAll('/', Platform.pathSeparator)
          .toLowerCase();
      while (true) {
        final prefix = common.toLowerCase();
        final separated = prefix.endsWith(Platform.pathSeparator)
            ? prefix
            : '$prefix${Platform.pathSeparator}';
        if (normalized == prefix || normalized.startsWith(separated)) break;
        final parent = Directory(common).parent.path;
        if (parent == common) return output;
        common = parent;
      }
    }
    return common;
  }

  List<String> _inputs = [];
  List<String> get inputs => List.unmodifiable(_inputs);
  String get input => _inputs.isEmpty ? '' : _inputs.first;
  set input(String value) => _inputs = value.isEmpty ? [] : [value];
  String get inputText =>
      _inputs.length <= 1 ? input : '已选择 ${_inputs.length} 个文件 · $input';
  String temp = '';
  String get effectiveTemp => temp.trim().isEmpty ? output : temp;
  bool deleteOuter = false;
  bool folderPerArchive = true;
  bool useRam = false;
  int ramMb = 16000;
  int parallel = 4;
  String ramDrive = '';
  static const defaultPresetNames = [
    'ikun',
    '爱坤',
    '爱坤',
    'ikun',
    '',
    '',
    '',
    '',
  ];
  static const builtinPresets = [
    {'Name': '爱坤', 'Password': '爱坤'},
    {'Name': 'ikun', 'Password': 'ikun'},
  ];
  List<Map<String, dynamic>> presets = [];
  List<String> _presetNames = List.filled(8, '');
  List<LayerRow> layers = List.generate(
    8,
    (_) => LayerRow(enabled: false, engine: 0, password: ''),
  );

  bool busy = false;
  double progress = 0;
  int filesDone = 0;
  int filesTotal = 0;
  int bytesDone = 0;
  double speed = 0;
  final Stopwatch _speedClock = Stopwatch()..start();
  int _speedBytes = 0;
  final Map<int, WorkProgress> workByTask = {};
  final Set<int> _terminalTasks = {};
  int _workSequence = 0;
  bool _workStopped = false;

  bool get hasWorkProgress => workByTask.isNotEmpty;

  WorkProgress? get activeWork {
    WorkProgress? running;
    WorkProgress? pending;
    WorkProgress? latest;
    for (final work in workByTask.values) {
      if (latest == null || work.sequence > latest.sequence) latest = work;
      if (!_terminalTasks.contains(work.index) &&
          (pending == null || work.sequence > pending.sequence)) {
        pending = work;
      }
      if (!_terminalTasks.contains(work.index) &&
          !work.finished &&
          (running == null || work.sequence > running.sequence)) {
        running = work;
      }
    }
    return running ?? pending ?? latest;
  }

  static int? _nonnegative(dynamic value) =>
      value is num && value.isFinite && value >= 0 ? value.toInt() : null;

  void _applyWorkProgress(Map<String, dynamic> event) {
    final index = _nonnegative(event['index']);
    final operation = _nonnegative(event['operation']);
    final completed = _nonnegative(event['completed']);
    final elapsed = _nonnegative(event['elapsed_ms']);
    final phase = event['phase'];
    final unit = event['unit'];
    if (index == null ||
        operation == null ||
        completed == null ||
        elapsed == null ||
        !const [
          'prepare',
          'decrypt',
          'extract',
          'scan',
          'publish',
        ].contains(phase) ||
        !const ['bytes', 'percent', 'items'].contains(unit)) {
      return;
    }
    final previous = workByTask[index];
    if (previous != null && operation < previous.operation) return;
    final layer = _nonnegative(event['layer']);
    final same =
        previous != null &&
        previous.operation == operation &&
        previous.phase == phase &&
        previous.layer == layer &&
        previous.unit == unit;
    if (same && previous.finished && event['finished'] != true) return;
    if (same &&
        (elapsed < previous.elapsedMs || completed < previous.completed)) {
      return;
    }
    final read = _nonnegative(event['read_bytes']);
    final written = _nonnegative(event['written_bytes']);
    if (same &&
        ((read != null &&
                previous.readBytes != null &&
                read < previous.readBytes!) ||
            (written != null &&
                previous.writtenBytes != null &&
                written < previous.writtenBytes!))) {
      return;
    }
    final milliseconds = elapsed - (same ? previous.elapsedMs : 0);
    double rate(int value, int before) => milliseconds <= 0 || value < before
        ? 0
        : (value - before) * 1000 / milliseconds;
    double? ioRate(int? value, int? before) => value == null
        ? null
        : same && before == null
        ? null
        : rate(value, before ?? 0);
    final attempt = same
        ? previous.attempt
        : previous != null && previous.phase == phase && previous.layer == layer
        ? previous.attempt + 1
        : 1;
    final received = same && milliseconds == 0 ? previous.receivedAt : _now();
    workByTask[index] = WorkProgress(
      index: index,
      layer: layer,
      operation: operation,
      phase: phase as String,
      unit: unit as String,
      completed: completed,
      total: _nonnegative(event['total']),
      readBytes: read,
      writtenBytes: written,
      elapsedMs: elapsed,
      finished: event['finished'] == true,
      attempt: attempt,
      sequence: ++_workSequence,
      receivedAt: received,
      unitRate: milliseconds == 0 && same
          ? previous.unitRate
          : rate(completed, same ? previous.completed : 0),
      readRate: read == null
          ? null
          : milliseconds == 0 && same
          ? previous.readRate
          : ioRate(read, same ? previous.readBytes : 0),
      writeRate: written == null
          ? null
          : milliseconds == 0 && same
          ? previous.writeRate
          : ioRate(written, same ? previous.writtenBytes : 0),
    );
    speed = 0;
    _syncWorkProgress();
  }

  void _syncWorkProgress() {
    if (hasWorkProgress) progress = progressValue ?? 0;
  }

  double? get progressValue {
    final work = activeWork;
    if (work == null) return progress.isFinite ? progress.clamp(0, 1) : 0;
    if (_runFailed && (work.fraction ?? 0) >= 1) return null;
    return work.fraction;
  }

  bool _rateIsCurrent(WorkProgress work) =>
      !_workStopped &&
      !work.finished &&
      !_terminalTasks.contains(work.index) &&
      _now().difference(work.receivedAt) < const Duration(milliseconds: 1500);

  String get stageContextText {
    final work = activeWork;
    if (work == null) return '任务进度';
    return '任务 ${work.index + 1}'
        '${work.layer == null ? '' : ' · 第 ${work.layer} 层'} · ${work.phaseName}'
        '${work.attempt > 1 ? ' · 重试 ${work.attempt - 1}' : ''}';
  }

  String get phasePercentText {
    final work = activeWork;
    if (work == null) return '${(progressValue! * 100).floor()}%';
    if (_runFailed && (work.fraction ?? 0) >= 1) return '阶段已结束';
    final value = progressValue;
    if (value == null) {
      return work.finished ? '当前阶段 已完成' : '当前阶段 计算中';
    }
    final percent = work.total == 0
        ? (work.finished ? 100 : 0)
        : ((work.completed * 100) ~/ work.total!).clamp(0, 100);
    return '当前阶段 $percent%';
  }

  String get workAmountText {
    final work = activeWork;
    if (work == null) return '已解密 $bytesText';
    final suffix = work.finished ? ' · 阶段完成' : '';
    if (work.unit == 'bytes') {
      return '已解密 ${_size(work.completed)}'
          '${work.total == null ? '' : ' / ${_size(work.total!)}'}$suffix';
    }
    if (work.unit == 'items') {
      return '${work.completed}${work.total == null ? '' : ' / ${work.total}'} 项$suffix';
    }
    return work.finished ? '阶段完成' : '当前归档';
  }

  String get workSpeedText {
    final work = activeWork;
    if (work == null) return speedText;
    final current = _rateIsCurrent(work);
    String bytes(double value) => '${_size((current ? value : 0).round())}/s';
    if (work.phase == 'decrypt') return '解密 ${bytes(work.unitRate)}';
    if (work.phase == 'extract') {
      return [
        if (work.writeRate != null) '写入 ${bytes(work.writeRate!)}',
        if (work.readRate != null) '读取 ${bytes(work.readRate!)}',
        if (work.writeRate == null && work.readRate == null) '读写速度待测',
      ].join(' · ');
    }
    if (work.unit == 'items') {
      final rate = current ? work.unitRate : 0;
      final label = switch (work.phase) {
        'publish' => '整理',
        'scan' => '扫描',
        _ => '准备',
      };
      return '$label ${rate.toStringAsFixed(1)} 项/s';
    }
    return '速度待测';
  }

  String status = '就绪。解压引擎已内置在程序中。';
  int? jobId;
  Timer? _poller;
  final List<String> logs = [];
  final DiagnosticLog _diagnostics = DiagnosticLog();
  String _runContext = '';
  String _reportSummary = '尚未收到原生报告';
  String? lastFailureLogPath;
  bool _failureLogAttempted = false;
  bool _polling = false;
  bool _runFailed = false;
  bool _disposed = false;
  final Map<int, TaskRow> tasks = {};
  List<TaskRow> get taskList =>
      tasks.values.toList()..sort((a, b) => a.index.compareTo(b.index));

  static const engineLabels = <int, String>{
    0: '自动',
    1: 'PEA',
    2: '7-Zip',
    3: 'Paranoia',
  };
  static const parallelOptions = <int, String>{1: '1', 2: '2', 3: '3', 4: '4'};

  String get version => core?.version ?? '2.4.6';

  String get configDir =>
      _configDirectory ??
      (settingsPath.isEmpty ? null : File(settingsPath).parent.path) ??
      Platform.environment['FOURFOLD_DATA'] ??
      File(Platform.resolvedExecutable).parent.path;

  void init() {
    final core = this.core;
    if (core == null) return;
    final data = core.init(configDir);
    settingsPath = (data['path'] as String?) ?? '';
    final settings =
        (data['settings'] as Map?)?.cast<String, dynamic>() ?? const {};
    applySettings({
      ...settings,
      if (settings['Entries'] == null && data['presets'] is List)
        'Entries': data['presets'],
    });
    if (data['error'] != null) {
      log('读取设置失败：${data['error']}', important: true);
    }
    log('就绪。解压引擎已内置在程序中。');
  }

  void applySettings(Map<String, dynamic> s) {
    final entries = s['Entries'] is List ? s['Entries'] as List : const [];
    presets = [
      for (final entry in entries)
        if (entry is Map &&
            entry['Name'] is String &&
            (entry['Name'] as String).trim().isNotEmpty)
          {
            'Name': entry['Name'],
            'Password':
                entry['Password'] as String? ??
                builtinPresets
                    .where((p) => p['Name'] == entry['Name'])
                    .firstOrNull?['Password'] ??
                '',
          },
    ];
    for (final entry in builtinPresets) {
      if (!presets.any((p) => p['Name'] == entry['Name'])) {
        presets.add(Map<String, dynamic>.from(entry));
      }
    }
    dynamic slot(String key, int index) {
      final raw = s[key];
      return raw is List && index < raw.length ? raw[index] : null;
    }

    _presetNames = List.generate(
      8,
      (i) => slot('LastPresetNames', i) as String? ?? defaultPresetNames[i],
    );
    for (var i = 0; i < 8; i++) {
      final selected = presets
          .where((p) => p['Name'] == _presetNames[i])
          .firstOrNull;
      final fallback = presets
          .where((p) => p['Name'] == defaultPresetNames[i])
          .firstOrNull;
      layers[i]
        ..enabled = slot('LayerEnabled', i) as bool? ?? i < 4
        ..engine = ((slot('LayerEngines', i) as num?)?.toInt() ?? 0).clamp(0, 3)
        ..password =
            slot('LastPasswords', i) as String? ??
            (selected?['Password'] as String?) ??
            (fallback?['Password'] as String?) ??
            '';
    }
    temp = (s['TempPath'] as String?) ?? '';
    _outputPath = ((s['OutputPath'] as String?) ?? '').trim();
    deleteOuter = s['DeleteOuter'] as bool? ?? false;
    useRam = s['UseRamDisk'] == true;
    ramMb = (s['RamDiskSizeMb'] as num?)?.toInt() ?? 16000;
    parallel = ((s['Parallelism'] as num?)?.toInt() ?? 4).clamp(1, 4);
    folderPerArchive = s['FolderPerArchive'] as bool? ?? true;
    _rememberSecrets();
  }

  Map<String, dynamic> buildSettings() => <String, dynamic>{
    'Entries': presets,
    'LastPasswords': layers.map((l) => l.password).toList(),
    'LastPresetNames': _presetNames,
    'LayerEngines': layers.map((l) => l.engine).toList(),
    'LayerEnabled': layers.map((l) => l.enabled).toList(),
    'UseRamDisk': useRam,
    'RamDiskSizeMb': ramMb,
    'TempPath': temp,
    'OutputPath': _outputPath,
    'DeleteOuter': deleteOuter,
    'PeaZipForm': 0,
    'Parallelism': parallel,
    'FolderPerArchive': folderPerArchive,
  };

  void persist() {
    try {
      final error = core?.saveSettings(buildSettings());
      if (error != null) log('保存设置失败：$error', important: true);
    } catch (error) {
      log('保存设置失败：$error', important: true);
    }
  }

  void _rememberSecrets() => _diagnostics.remember([
    ...layers.map((l) => l.password),
    ...presets.map((p) => p['Password'] as String? ?? ''),
  ]);

  void log(String line, {bool important = false}) {
    _rememberSecrets();
    final stamp = DateTime.now().toIso8601String().substring(11, 19);
    logs.add(_diagnostics.record('[$stamp] $line', important: important));
    if (logs.length > 4000) logs.removeRange(0, logs.length - 4000);
    if (!_disposed) notifyListeners();
  }

  String displayPath(String path) {
    _rememberSecrets();
    return _diagnostics.redact(path);
  }

  void setInput(String value) => setInputs(value.isEmpty ? [] : [value]);

  void setInputs(Iterable<String> values) {
    _inputs = values.where((path) => path.isNotEmpty).toSet().toList();
    notifyListeners();
  }

  void setOutput(String value) {
    _outputPath = value.trim();
    persist();
    notifyListeners();
  }

  void setTemp(String value) {
    temp = value;
    persist();
    notifyListeners();
  }

  void setDeleteOuter(bool value) {
    deleteOuter = value;
    persist();
    notifyListeners();
  }

  void setParallel(int value) {
    parallel = value;
    persist();
    notifyListeners();
  }

  void setUseRam(bool value) {
    useRam = value;
    persist();
    notifyListeners();
  }

  void setFolderPerArchive(bool value) {
    folderPerArchive = value;
    persist();
    notifyListeners();
  }

  void setLayerEnabled(int index, bool value) {
    layers[index].enabled = value;
    persist();
    notifyListeners();
  }

  void setLayerEngine(int index, int value) {
    layers[index].engine = value;
    persist();
    notifyListeners();
  }

  void setLayerPassword(int index, String value) {
    layers[index].password = value;
    _presetNames[index] =
        presets.where((p) => p['Password'] == value).firstOrNull?['Name']
            as String? ??
        '';
    layers[index].enabled = value.isNotEmpty || layers[index].enabled;
    notifyListeners();
  }

  void commitLayers() => persist();

  String? validate() {
    if (input.isEmpty) return '请选择要解压的外层文件';
    if (output.isEmpty) return '请选择解压输出位置';
    if (!layers.any((l) => l.enabled)) return '至少启用一层';
    return null;
  }

  String _diagnosticContext() {
    final header = StringBuffer()
      ..writeln('FourFold $version 诊断报告')
      ..writeln('配置文件：${settingsPath.isEmpty ? '（原生未返回路径）' : settingsPath}')
      ..writeln('配置目录：$configDir')
      ..writeln(_inputs.length <= 1
          ? '外层文件：$input'
          : '外层文件（${_inputs.length} 个）：')
      ..writeAll(_inputs.length > 1
          ? _inputs.map((path) => '  $path\n')
          : const <String>[] )
      ..writeln('输出目录：$output')
      ..writeln('输出模式：${automaticOutput ? '自动跟随输入父目录' : '手动指定'}')
      ..writeln('临时目录设置：${temp.trim().isEmpty ? '（自动）' : temp}')
      ..writeln('有效临时目录：$effectiveTemp')
      ..writeln('按倒数第二层归档名建文件夹：$folderPerArchive')
      ..writeln('成功后删除原文件：$deleteOuter')
      ..writeln('同时解压：$parallel')
      ..writeln('使用 RAM 盘：$useRam · 容量：$ramMb MB · 挂载：$ramDrive')
      ..writeln('层设置：');
    for (var i = 0; i < layers.length; i++) {
      final layer = layers[i];
      header.writeln(
        '  第${i + 1}层：${layer.enabled ? '启用' : '关闭'} · 引擎 ${layer.engine} (${engineLabels[layer.engine]})',
      );
    }
    return header.toString();
  }

  String buildDiagnosticReport() {
    _rememberSecrets();
    final context =
        StringBuffer(_runContext.isEmpty ? _diagnosticContext() : _runContext)
          ..writeln('导出时间：${DateTime.now().toIso8601String()}')
          ..writeln('当前状态：$status')
          ..writeln('原生报告：$_reportSummary')
          ..writeln('实际输出路径（${outputPaths.length} 项）：');
    for (final path in outputPaths.take(64)) {
      context.writeln('  $path');
    }
    if (outputPaths.length > 64) context.writeln('  [其余路径已省略]');
    context.writeln('逐任务最终输出目录：');
    for (final row in taskList.take(64)) {
      final number = row.index + 1;
      for (final path in row.outputs.take(64)) {
        context.writeln('  任务 $number：$path');
      }
    }
    return _diagnostics.render(context.toString(), logs);
  }

  Future<String?> exportLog(String location, {bool automatic = false}) async {
    try {
      final report = buildDiagnosticReport();
      final file = File(location);
      if (automatic) await file.parent.create(recursive: true);
      await file.writeAsString(report, flush: true);
      if (automatic) {
        lastFailureLogPath = location;
        status = _diagnostics.redact('$status · 诊断日志：$location');
      }
      log('${automatic ? '失败诊断日志已保存' : '日志已导出'}：$location', important: true);
      return location;
    } catch (error) {
      final message = _diagnostics.redact('日志写入失败：$location：$error');
      status = '$status · $message';
      log(message, important: true);
      return null;
    }
  }

  Future<void> _saveFailureLog() async {
    if (_failureLogAttempted) return;
    _failureLogAttempted = true;
    final stamp = DateTime.now().toIso8601String().replaceAll(
      RegExp(r'[:.\-]'),
      '',
    );
    final path =
        '$configDir${Platform.pathSeparator}logs${Platform.pathSeparator}FourFold-failure-$stamp.txt';
    await exportLog(path, automatic: true);
  }

  Future<void> _fail(String message) async {
    status = _diagnostics.redact(message);
    log(message, important: true);
    _finish();
    await _saveFailureLog();
  }

  Map<String, dynamic> buildRequest() => <String, dynamic>{
    'inputs': List<String>.of(_inputs),
    'output': output,
    'temp': effectiveTemp,
    'parallelism': parallel,
    'delete_outer': deleteOuter,
    'folder_per_archive': folderPerArchive,
    'vault': presets.map((p) => p['Password'] as String? ?? '').toList(),
    'layers': layers
        .map(
          (l) => <String, dynamic>{
            'enabled': l.enabled,
            'engine': l.engine,
            'password': l.password,
          },
        )
        .toList(),
  };

  Future<void> start() async {
    final problem = validate();
    if (problem != null) {
      status = problem;
      log(problem);
      return;
    }
    _diagnostics.beginRun();
    persist();
    _rememberSecrets();
    _runContext = _diagnosticContext();
    _reportSummary = '尚未收到原生报告';
    _failureLogAttempted = false;
    lastFailureLogPath = null;
    _runFailed = false;
    outputPaths.clear();
    tasks.clear();
    workByTask.clear();
    _terminalTasks.clear();
    _workSequence = 0;
    _workStopped = false;
    progress = 0;
    filesDone = 0;
    filesTotal = 0;
    bytesDone = 0;
    speed = 0;
    _speedClock.reset();
    _speedBytes = 0;
    busy = true;
    status = '正在启动…';
    final request = buildRequest();
    try {
      final id = core?.start(request) ?? 0;
      if (id == 0) {
        await _fail('启动失败：原生核心未返回任务编号，请检查输入与层设置');
        return;
      }
      jobId = id;
      log('开始解压：${_inputs.length} 个文件', important: true);
      _poller?.cancel();
      _poller = Timer.periodic(
        const Duration(milliseconds: 120),
        (_) => poll(),
      );
    } catch (error) {
      await _fail('启动失败：$error');
    }
    if (!_disposed) notifyListeners();
  }

  Future<void> poll() async {
    final id = jobId;
    if (id == null || _polling || _disposed) return;
    _polling = true;
    try {
      await applyPoll(core?.poll(id) ?? const <String, dynamic>{});
    } catch (error) {
      await _fail('原生轮询失败：$error');
    } finally {
      _polling = false;
    }
  }

  Future<void> applyPoll(Map<String, dynamic> data) async {
    _rememberSecrets();
    final events = (data['events'] as List?) ?? const [];
    for (final raw in events) {
      if (raw is! Map) continue;
      final event = raw.cast<String, dynamic>();
      switch (event['kind']) {
        case 'log':
          log('${event['text']}');
        case 'status':
          status = _diagnostics.redact('${event['text']}');
          log('原生状态：$status', important: true);
        case 'work_progress':
          _applyWorkProgress(event);
        case 'bytes':
          bytesDone += (event['delta'] as num?)?.toInt() ?? 0;
          final elapsed = _speedClock.elapsedMilliseconds;
          if (!hasWorkProgress && elapsed >= 300) {
            final delta = bytesDone - _speedBytes;
            speed = delta <= 0 ? 0 : delta / (elapsed / 1000);
            _speedClock.reset();
            _speedBytes = bytesDone;
          }
        case 'progress':
          filesTotal = (event['total'] as num?)?.toInt() ?? 0;
          filesDone = (event['finished'] as num?)?.toInt() ?? 0;
          if (!hasWorkProgress) {
            progress = filesTotal == 0 ? 0 : filesDone / filesTotal;
          }
        case 'task_outputs':
          final index = (event['index'] as num?)?.toInt();
          final paths = event['outputs'];
          if (index == null || paths is! List) continue;
          final source = event['input'] as String? ?? '';
          final row = tasks.putIfAbsent(
            index,
            () => TaskRow(index: index, file: _diagnostics.redact(source)),
          );
          if (source.isNotEmpty) row.file = _diagnostics.redact(source);
          row.outputs
            ..clear()
            ..addAll(paths.whereType<String>().where((p) => p.isNotEmpty));
          row._hasStructuredOutputs = true;
          if (!_terminalTasks.contains(index)) row.state = '等待任务完成';
          row.updated = DateTime.now();
        case 'task':
          final index = (event['index'] as num?)?.toInt() ?? 0;
          final detail = _diagnostics.redact(
            (event['detail'] ?? '').toString(),
          );
          final state = _diagnostics.redact((event['state'] ?? '').toString());
          final hasSource = state.contains('解压') || state.contains('准备');
          final row = tasks.putIfAbsent(
            index,
            () => TaskRow(index: index, file: hasSource ? detail : ''),
          );
          if (row.file.isEmpty && hasSource) row.file = detail;
          if (!row._hasStructuredOutputs || !hasSource) row.state = state;
          row.detail = detail;
          row.updated = DateTime.now();
          if (row.failed || state == '完成') _terminalTasks.add(index);
          _syncWorkProgress();
          if (row.failed) {
            _runFailed = true;
            log('原生任务 ${index + 1} ${row.state}：$detail', important: true);
          }
      }
    }
    final report = data['report'];
    if (report is Map) {
      final returnedPaths = report['outputs'];
      if (returnedPaths is List) {
        outputPaths
          ..clear()
          ..addAll(
            returnedPaths.whereType<String>().where((p) => p.isNotEmpty),
          );
      }
      if (report['error'] != null) {
        _runFailed = true;
        _reportSummary = '原生报告错误';
        status = '失败';
        log('原生报告失败：${report['error']}', important: true);
      } else {
        final ok = (report['succeeded'] as num?)?.toInt() ?? 0;
        final failures = (report['failures'] as List?) ?? const [];
        // Older cores only report batch paths. Associate them only for one input.
        if (returnedPaths is List &&
            ok == 1 &&
            failures.isEmpty &&
            filesTotal <= 1 &&
            tasks.length <= 1 &&
            outputPaths.isNotEmpty) {
          final row =
              tasks.values.firstOrNull ??
              (input.isEmpty
                  ? null
                  : tasks.putIfAbsent(
                      0,
                      () => TaskRow(index: 0, file: _diagnostics.redact(input)),
                    ));
          if (row != null && !row._hasStructuredOutputs && !row.failed) {
            if (row.file.isEmpty && row.index == 0) {
              row.file = _diagnostics.redact(input);
            }
            row.outputs
              ..clear()
              ..addAll(outputPaths);
            row.state = '完成';
          }
        }
        if (failures.isEmpty && ok > 0) {
          for (final row in tasks.values) {
            if (!row.failed) {
              row.state = '完成';
              _terminalTasks.add(row.index);
            }
          }
        }
        _reportSummary = '成功 $ok 个；失败 ${failures.length} 个';
        _runFailed = _runFailed || failures.isNotEmpty;
        if (!hasWorkProgress && !_runFailed) progress = 1;
        status = failures.isEmpty
            ? '完成：$ok 个文件'
            : '完成 $ok 个，失败 ${failures.length} 个';
        log(status, important: true);
        for (final failure in failures) {
          if (failure is Map) {
            log(
              '原生报告失败：${failure['path']}：${failure['error']}',
              important: true,
            );
          }
        }
      }
    }
    if (data['error'] != null) {
      _reportSummary = '原生轮询错误';
      await _fail('原生轮询失败：${data['error']}');
      return;
    }
    _syncWorkProgress();
    if (data['done'] == true) _finish();
    if (_runFailed && (report is Map || data['done'] == true)) {
      await _saveFailureLog();
    }
    if (!_disposed) notifyListeners();
  }

  void _finish() {
    _poller?.cancel();
    _poller = null;
    busy = false;
    speed = 0;
    _workStopped = true;
    jobId = null;
    notifyListeners();
  }

  static String _size(int bytes) {
    if (bytes <= 0) return '0 B';
    const units = ['B', 'KB', 'MB', 'GB', 'TB'];
    var value = bytes.toDouble();
    var unit = 0;
    while (value >= 1024 && unit < units.length - 1) {
      value /= 1024;
      unit++;
    }
    return unit == 0
        ? '${value.toStringAsFixed(0)} B'
        : '${value.toStringAsFixed(1)} ${units[unit]}';
  }

  String get bytesText => _size(bytesDone);

  String get speedText => speed <= 0 || _speedClock.elapsedMilliseconds >= 1500
      ? '—'
      : '${_size(speed.round())}/s';

  String get filesText =>
      filesTotal == 0 ? '等待任务' : '任务 $filesDone / $filesTotal';

  Future<String?> createRam(int megabytes) async {
    final result = core?.createRam(megabytes) ?? const <String, dynamic>{};
    if (result['error'] != null) return '${result['error']}';
    ramDrive = '${result['drive']}';
    log('RAM 盘已挂载：$ramDrive');
    notifyListeners();
    return null;
  }

  Future<String?> releaseRam() async {
    if (ramDrive.isEmpty) return '当前没有挂载的 RAM 盘';
    final error = core?.releaseRam(ramDrive);
    if (error != null) return error;
    log('RAM 盘已释放：$ramDrive');
    ramDrive = '';
    notifyListeners();
    return null;
  }

  String get ramState => ramDrive.isEmpty ? '未挂载 RAM 盘' : 'RAM 盘 $ramDrive 已挂载';

  void openPath(String path) {
    final error = core?.openPath(path);
    if (error != null) log(error);
  }

  @override
  void dispose() {
    _disposed = true;
    _poller?.cancel();
    super.dispose();
  }
}
