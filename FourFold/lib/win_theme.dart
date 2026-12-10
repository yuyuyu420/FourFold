import 'dart:ffi';
import 'dart:io';

import 'package:ffi/ffi.dart';

// Windows 标题栏跟随应用明暗：DWM 沉浸式深色模式（20，Win10 1809+；回退 19）。
// 不使用 Flutter 插件，直接调用 user32 / dwmapi。
typedef _FindWindowC = IntPtr Function(Pointer<Utf16>, Pointer<Utf16>);
typedef _FindWindowD = int Function(Pointer<Utf16>, Pointer<Utf16>);
typedef _DwmSetC = Int32 Function(IntPtr, Uint32, Pointer<Uint8>, Uint32);
typedef _DwmSetD = int Function(int, int, Pointer<Uint8>, int);
typedef _SetWindowPosC = Int32 Function(IntPtr, IntPtr, Int32, Int32, Int32, Int32, Uint32);
typedef _SetWindowPosD = int Function(int, int, int, int, int, int, int);

const _swpNomove = 0x0002;
const _swpNosize = 0x0001;
const _swpNozorder = 0x0004;
const _swpNoactivate = 0x0010;
const _swpFramechanged = 0x0020;

_DwmSetD? _dwmSet;
_SetWindowPosD? _setWindowPos;
_FindWindowD? _findWindow;
bool _lastDark = false;
bool _initialized = false;

void _init() {
  if (_initialized || !Platform.isWindows) return;
  _initialized = true;
  try {
    final dwm = DynamicLibrary.open('dwmapi.dll');
    final user = DynamicLibrary.open('user32.dll');
    _dwmSet = dwm.lookupFunction<_DwmSetC, _DwmSetD>('DwmSetWindowAttribute');
    _setWindowPos = user.lookupFunction<_SetWindowPosC, _SetWindowPosD>('SetWindowPos');
    _findWindow = user.lookupFunction<_FindWindowC, _FindWindowD>('FindWindowW');
  } catch (_) {
    // 非 Windows 或系统组件缺失时静默跳过。
  }
}

/// 让原生标题栏与内容区保持一致（深色 / 浅色）。
void syncWindowChrome(bool dark) {
  if (!Platform.isWindows) return;
  _init();
  final findWindow = _findWindow;
  final dwmSet = _dwmSet;
  final setWindowPos = _setWindowPos;
  if (findWindow == null || dwmSet == null || setWindowPos == null) return;
  if (dark == _lastDark) return;
  _lastDark = dark;

  final className = 'FLUTTER_RUNNER_WIN32_WINDOW'.toNativeUtf16();
  try {
    final hwnd = findWindow(className, nullptr);
    if (hwnd == 0) return;
    final value = calloc<Int32>()..value = dark ? 1 : 0;
    try {
      // 20 = DWMWA_USE_IMMERSIVE_DARK_MODE，旧版系统用 19。
      if (dwmSet(hwnd, 20, value.cast<Uint8>(), 4) != 0) {
        dwmSet(hwnd, 19, value.cast<Uint8>(), 4);
      }
    } finally {
      calloc.free(value);
    }
    setWindowPos(
      hwnd,
      0,
      0,
      0,
      0,
      0,
      _swpNomove | _swpNosize | _swpNozorder | _swpNoactivate | _swpFramechanged,
    );
  } finally {
    calloc.free(className);
  }
}
