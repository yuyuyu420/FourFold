import 'dart:convert';
import 'dart:ffi';
import 'dart:io';
import 'dart:isolate';

import 'package:ffi/ffi.dart';

typedef _VersionC = Pointer<Utf8> Function();
typedef _VersionD = Pointer<Utf8> Function();
typedef _InitC = Pointer<Utf8> Function(Pointer<Utf8>);
typedef _InitD = Pointer<Utf8> Function(Pointer<Utf8>);
typedef _StringC = Pointer<Utf8> Function(Pointer<Utf8>);
typedef _StringD = Pointer<Utf8> Function(Pointer<Utf8>);
typedef _StartC = Uint64 Function(Pointer<Utf8>);
typedef _StartD = int Function(Pointer<Utf8>);
typedef _PollC = Pointer<Utf8> Function(Uint64);
typedef _PollD = Pointer<Utf8> Function(int);
typedef _RamCreateC = Pointer<Utf8> Function(Uint32);
typedef _RamCreateD = Pointer<Utf8> Function(int);
typedef _PickC = Pointer<Utf8> Function(Pointer<Utf8>, Pointer<Utf8>, Pointer<Utf8>);
typedef _PickD = Pointer<Utf8> Function(Pointer<Utf8>, Pointer<Utf8>, Pointer<Utf8>);
typedef _FreeC = Void Function(Pointer<Utf8>);
typedef _FreeD = void Function(Pointer<Utf8>);

/// 在后台 isolate 里弹原生对话框，避免阻塞 Flutter 的 UI 线程。
Future<Map<String, dynamic>> pickPathAsync(String kind, {String initial = '', String suggested = ''}) =>
    Isolate.run(() => CoreFfi.open().pick(kind, initial, suggested));

class CoreFfi {
  CoreFfi(this._lib);

  final DynamicLibrary _lib;

  static CoreFfi open() {
    for (final candidate in _candidates()) {
      if (File(candidate).existsSync()) {
        return CoreFfi(DynamicLibrary.open(candidate));
      }
    }
    return CoreFfi(DynamicLibrary.process());
  }

  static List<String> _candidates() {
    final exe = Platform.resolvedExecutable;
    final dir = File(exe).parent.path;
    return <String>[
      '$dir\\fourlayer_native.dll',
      'fourlayer_native.dll',
      r'D:\dsh\yu\FourLayerExtractor.Native\target\x86_64-pc-windows-gnullvm\release\fourlayer_native.dll',
    ];
  }

  late final _VersionD _version = _lib.lookupFunction<_VersionC, _VersionD>('fl_version');
  late final _InitD _init = _lib.lookupFunction<_InitC, _InitD>('fl_init');
  late final _StringD _save = _lib.lookupFunction<_StringC, _StringD>('fl_settings_save');
  late final _StringD _openPath = _lib.lookupFunction<_StringC, _StringD>('fl_open_path');
  late final _RamCreateD _ramCreate = _lib.lookupFunction<_RamCreateC, _RamCreateD>('fl_ram_create');
  late final _StringD _ramRelease = _lib.lookupFunction<_StringC, _StringD>('fl_ram_release');
  late final _PickD _pick = _lib.lookupFunction<_PickC, _PickD>('fl_pick');
  late final _StartD _start = _lib.lookupFunction<_StartC, _StartD>('fl_start');
  late final _PollD _poll = _lib.lookupFunction<_PollC, _PollD>('fl_poll');
  late final _FreeD _free = _lib.lookupFunction<_FreeC, _FreeD>('fl_free');

  String get version => _take(_version());

  /// 返回 (settings, path, presets)。
  Map<String, dynamic> init(String configDir) => _json(_call(_init, configDir));

  /// 返回 null 表示成功，否则是错误 JSON。
  String? saveSettings(Map<String, dynamic> settings) =>
      _maybeError(_call(_save, jsonEncode(settings)));

  String? openPath(String path) => _maybeError(_call(_openPath, path));

  Map<String, dynamic> createRam(int megabytes) => _json(_take(_ramCreate(megabytes)));

  String? releaseRam(String drive) => _maybeError(_call(_ramRelease, drive));

  /// 原生文件对话框（file / folder / save），在独立 isolate 里调用以免卡住界面。
  Map<String, dynamic> pick(String kind, String initial, String suggested) {
    final kindPtr = _toNative(kind);
    final initialPtr = _toNative(initial);
    final suggestedPtr = _toNative(suggested);
    try {
      return _json(_take(_pick(kindPtr, initialPtr, suggestedPtr)));
    } finally {
      calloc.free(kindPtr);
      calloc.free(initialPtr);
      calloc.free(suggestedPtr);
    }
  }

  int start(Map<String, dynamic> request) {
    final pointer = _toNative(jsonEncode(request));
    try {
      return _start(pointer);
    } finally {
      calloc.free(pointer);
    }
  }

  Map<String, dynamic> poll(int id) => _json(_take(_poll(id)));

  String _call(Pointer<Utf8> Function(Pointer<Utf8>) fn, String argument) {
    final pointer = _toNative(argument);
    try {
      return _take(fn(pointer));
    } finally {
      calloc.free(pointer);
    }
  }

  Pointer<Utf8> _toNative(String value) {
    final bytes = utf8.encode(value);
    final pointer = calloc<Uint8>(bytes.length + 1);
    pointer.asTypedList(bytes.length + 1)
      ..setAll(0, bytes)
      ..[bytes.length] = 0;
    return pointer.cast<Utf8>();
  }

  String _take(Pointer<Utf8> pointer) {
    if (pointer == nullptr) return '';
    final text = pointer.toDartString();
    _free(pointer);
    return text;
  }

  Map<String, dynamic> _json(String raw) {
    if (raw.isEmpty) return <String, dynamic>{};
    final decoded = jsonDecode(raw);
    return decoded is Map<String, dynamic> ? decoded : <String, dynamic>{};
  }

  String? _maybeError(String raw) {
    if (raw.isEmpty) return null;
    final value = _json(raw);
    final message = value['error'];
    return message is String ? message : null;
  }
}
