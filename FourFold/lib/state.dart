import 'dart:async';
import 'dart:io';

import 'package:flutter/foundation.dart';

import 'ffi/core.dart';

class LayerRow {
  LayerRow({required this.enabled, required this.engine, required this.password});
  bool enabled;
  int engine;
  String password;
}

class TaskRow {
  TaskRow({required this.index, required this.file});
  final int index;
  final String file;
  String state = '等待中';
  String detail = '';
  DateTime updated = DateTime.now();
}

class AppState extends ChangeNotifier {
  AppState() : core = CoreFfi.open();

  /// 给 golden / widget 测试用的离线状态：不连 Rust 核心，不读写真实设置。
  AppState.preview({Map<String, dynamic>? settings}) : core = null {
    output = r'D:\输出';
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
  }

  final CoreFfi? core;

  String settingsPath = '';
  String output = '';
  String input = '';
  String temp = '';
  bool deleteOuter = false;
  bool folderPerArchive = true;
  bool useRam = false;
  int ramMb = 16000;
  int parallel = 4;
  String ramDrive = '';
  List<Map<String, dynamic>> presets = [];
  List<LayerRow> layers = List.generate(8, (_) => LayerRow(enabled: false, engine: 0, password: ''));

  bool busy = false;
  double progress = 0;
  int filesDone = 0;
  int filesTotal = 0;
  int bytesDone = 0;
  double speed = 0;
  final Stopwatch _speedClock = Stopwatch()..start();
  int _speedBytes = 0;
  String status = '就绪。解压引擎已内置在程序中。';
  int? jobId;
  Timer? _poller;
  final List<String> logs = [];
  final Map<int, TaskRow> tasks = {};
  List<TaskRow> get taskList => tasks.values.toList()..sort((a, b) => a.index.compareTo(b.index));

  static const engineLabels = <int, String>{0: '自动', 1: 'PEA', 2: '7-Zip', 3: 'Paranoia'};
  static const parallelOptions = <int, String>{1: '1', 2: '2', 3: '3', 4: '4'};

  String get version => core?.version ?? '2.4.3';

  String get configDir =>
      Platform.environment['FOURFOLD_DATA'] ??
      File(Platform.resolvedExecutable).parent.path;

  void init() {
    final core = this.core;
    if (core == null) return;
    final data = core.init(configDir);
    if (data['error'] != null) {
      log('读取设置失败：${data['error']}');
    }
    settingsPath = (data['path'] as String?) ?? '';
    final settings = (data['settings'] as Map?)?.cast<String, dynamic>() ?? const {};
    applySettings(settings);
    final entries = (data['presets'] as List?) ?? const [];
    presets = entries.map((e) => (e as Map).cast<String, dynamic>()).toList();
    log('就绪。解压引擎已内置在程序中。');
  }

  void applySettings(Map<String, dynamic> s) {
    List<String> strings(String key, int length, [String fallback = '']) {
      final raw = (s[key] as List?) ?? const [];
      return List<String>.generate(length, (i) => i < raw.length ? '${raw[i]}' : fallback);
    }

    List<bool> bools(String key, int length, [bool fallback = false]) {
      final raw = (s[key] as List?) ?? const [];
      return List<bool>.generate(length, (i) => i < raw.length ? raw[i] == true : fallback);
    }

    List<int> numbers(String key, int length) {
      final raw = (s[key] as List?) ?? const [];
      return List<int>.generate(length, (i) => i < raw.length ? (raw[i] as num).toInt() : 0);
    }

    final passwords = strings('LastPasswords', 8);
    final engines = numbers('LayerEngines', 8);
    final enabled = bools('LayerEnabled', 8, true);
    for (var i = 0; i < 8; i++) {
      layers[i]
        ..enabled = enabled[i]
        ..engine = engines[i].clamp(0, 3)
        ..password = passwords[i];
    }
    temp = (s['TempPath'] as String?) ?? configDir;
    useRam = s['UseRamDisk'] == true;
    ramMb = (s['RamDiskSizeMb'] as num?)?.toInt() ?? 16000;
    parallel = ((s['Parallelism'] as num?)?.toInt() ?? 4).clamp(1, 4);
    folderPerArchive = s['FolderPerArchive'] as bool? ?? true;
  }

  Map<String, dynamic> buildSettings() => <String, dynamic>{
        'Entries': presets,
        'LastPasswords': layers.map((l) => l.password).toList(),
        'LastPresetNames': List<String>.filled(8, ''),
        'LayerEngines': layers.map((l) => l.engine).toList(),
        'LayerEnabled': layers.map((l) => l.enabled).toList(),
        'UseRamDisk': useRam,
        'RamDiskSizeMb': ramMb,
        'TempPath': temp,
        'PeaZipForm': 0,
        'Parallelism': parallel,
        'FolderPerArchive': folderPerArchive,
      };

  void persist() {
    final error = core?.saveSettings(buildSettings());
    if (error != null) log('保存设置失败：$error');
  }

  void log(String line) {
    final stamp = DateTime.now().toIso8601String().substring(11, 19);
    logs.add('[$stamp] $line');
    if (logs.length > 4000) logs.removeRange(0, logs.length - 4000);
    notifyListeners();
  }

  void setInput(String value) {
    input = value;
    notifyListeners();
  }

  void setOutput(String value) {
    output = value;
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

  void start() {
    final problem = validate();
    if (problem != null) {
      log(problem);
      status = problem;
      notifyListeners();
      return;
    }
    persist();
    tasks.clear();
    progress = 0;
    filesDone = 0;
    filesTotal = 0;
    bytesDone = 0;
    speed = 0;
    _speedClock.reset();
    _speedBytes = 0;
    busy = true;
    status = '正在启动…';
    final request = <String, dynamic>{
      'inputs': [input],
      'output': output,
      'temp': temp,
      'parallelism': parallel,
      'delete_outer': deleteOuter,
      'folder_per_archive': folderPerArchive,
      'vault': presets.map((p) => '${p['Password']}').toList(),
      'layers': layers
          .map((l) => <String, dynamic>{'enabled': l.enabled, 'engine': l.engine, 'password': l.password})
          .toList(),
    };
    final id = core?.start(request) ?? 0;
    if (id == 0) {
      busy = false;
      status = '启动失败：请检查输入与层设置';
      log(status);
      notifyListeners();
      return;
    }
    jobId = id;
    log('开始解压：$input');
    _poller?.cancel();
    _poller = Timer.periodic(const Duration(milliseconds: 120), (_) => poll());
    notifyListeners();
  }

  void poll() {
    final id = jobId;
    if (id == null) return;
    final data = core?.poll(id) ?? const <String, dynamic>{};
    if (data['error'] != null) {
      _finish();
      return;
    }
    final events = (data['events'] as List?) ?? const [];
    for (final raw in events) {
      final event = (raw as Map).cast<String, dynamic>();
      switch (event['kind']) {
        case 'log':
          log('${event['text']}');
        case 'status':
          status = '${event['text']}';
        case 'bytes':
          bytesDone += (event['delta'] as num?)?.toInt() ?? 0;
          final elapsed = _speedClock.elapsedMilliseconds;
          if (elapsed >= 300) {
            final delta = bytesDone - _speedBytes;
            speed = delta <= 0 ? 0 : delta / (elapsed / 1000);
            _speedClock.reset();
            _speedBytes = bytesDone;
          }
        case 'progress':
          filesTotal = (event['total'] as num?)?.toInt() ?? 0;
          filesDone = (event['finished'] as num?)?.toInt() ?? 0;
          progress = filesTotal == 0 ? 0 : filesDone / filesTotal;
        case 'task':
          final index = (event['index'] as num?)?.toInt() ?? 0;
          final row = tasks.putIfAbsent(index, () => TaskRow(index: index, file: '${event['detail']}'));
          row.state = '${event['state']}';
          row.detail = '${event['detail']}';
          row.updated = DateTime.now();
      }
    }
    final report = data['report'];
    if (report is Map<String, dynamic>) {
      if (report['error'] != null) {
        log('失败：${report['error']}');
        status = '失败';
      } else {
        final ok = (report['succeeded'] as num?)?.toInt() ?? 0;
        final failures = (report['failures'] as List?) ?? const [];
        progress = 1;
        status = failures.isEmpty ? '完成：$ok 个文件' : '完成 $ok 个，失败 ${failures.length} 个';
        log(status);
        for (final failure in failures) {
          log('  ✗ ${(failure as Map)['path']}：${failure['error']}');
        }
      }
    }
    if (data['done'] == true) _finish();
    notifyListeners();
  }

  void _finish() {
    _poller?.cancel();
    _poller = null;
    busy = false;
    speed = 0;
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
    return unit == 0 ? '${value.toStringAsFixed(0)} B' : '${value.toStringAsFixed(1)} ${units[unit]}';
  }

  String get bytesText => _size(bytesDone);

  String get speedText => speed <= 0 ? '—' : '${_size(speed.round())}/s';

  String get filesText => filesTotal == 0 ? '等待开始' : '$filesDone / $filesTotal 文件';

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
    _poller?.cancel();
    super.dispose();
  }
}
