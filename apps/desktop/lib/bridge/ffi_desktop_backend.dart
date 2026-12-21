import 'dart:convert';
import 'dart:ffi';
import 'dart:io';

import 'package:ffi/ffi.dart';

import '../models/desktop_action.dart';
import '../models/desktop_snapshot.dart';
import 'desktop_backend.dart';

typedef _GetSnapshotNative = Pointer<Utf8> Function();
typedef _GetSnapshotDart = Pointer<Utf8> Function();

typedef _TickNative = Pointer<Utf8> Function(Uint8 visible, Uint8 focused);
typedef _TickDart = Pointer<Utf8> Function(int visible, int focused);

typedef _DispatchNative = Pointer<Utf8> Function(Pointer<Utf8> actionJson);
typedef _DispatchDart = Pointer<Utf8> Function(Pointer<Utf8> actionJson);

typedef _SetVisibleNative = Void Function(Uint8 visible);
typedef _SetVisibleDart = void Function(int visible);

typedef _ShutdownNative = Void Function();
typedef _ShutdownDart = void Function();

typedef _FreeStringNative = Void Function(Pointer<Utf8> ptr);
typedef _FreeStringDart = void Function(Pointer<Utf8> ptr);

/// Production `dart:ffi` bridge calling into `mygigadesktop.dll`.
class FfiDesktopBackend implements DesktopBackend {
  FfiDesktopBackend._(DynamicLibrary lib)
      : _getSnapshot = lib.lookupFunction<_GetSnapshotNative, _GetSnapshotDart>(
            'mygiga_desktop_get_snapshot'),
        _tick = lib.lookupFunction<_TickNative, _TickDart>(
            'mygiga_desktop_tick'),
        _dispatch = lib.lookupFunction<_DispatchNative, _DispatchDart>(
            'mygiga_desktop_dispatch'),
        _setVisible = lib.lookupFunction<_SetVisibleNative, _SetVisibleDart>(
            'mygiga_desktop_set_window_visible'),
        _shutdown = lib.lookupFunction<_ShutdownNative, _ShutdownDart>(
            'mygiga_desktop_shutdown'),
        _freeString = lib.lookupFunction<_FreeStringNative, _FreeStringDart>(
            'mygiga_free_string');

  factory FfiDesktopBackend.open() {
    final exeDir = File(Platform.resolvedExecutable).parent.path;
    final localDll = File('$exeDir${Platform.pathSeparator}mygigadesktop.dll');
    final lib = localDll.existsSync()
        ? DynamicLibrary.open(localDll.path)
        : DynamicLibrary.open('mygigadesktop.dll');
    return FfiDesktopBackend._(lib);
  }

  final _GetSnapshotDart _getSnapshot;
  final _TickDart _tick;
  final _DispatchDart _dispatch;
  final _SetVisibleDart _setVisible;
  final _ShutdownDart _shutdown;
  final _FreeStringDart _freeString;

  DesktopSnapshot _decodeAndFree(Pointer<Utf8> ptr) {
    if (ptr == nullptr) {
      throw StateError('mygigadesktop.dll returned null snapshot pointer.');
    }
    try {
      final raw = ptr.toDartString();
      final map = jsonDecode(raw) as Map<String, dynamic>;
      return DesktopSnapshot.fromJson(map);
    } finally {
      _freeString(ptr);
    }
  }

  @override
  DesktopSnapshot getSnapshot() => _decodeAndFree(_getSnapshot());

  @override
  DesktopSnapshot tick({
    required bool windowVisible,
    required bool windowFocused,
  }) {
    return _decodeAndFree(_tick(windowVisible ? 1 : 0, windowFocused ? 1 : 0));
  }

  @override
  DesktopSnapshot dispatch(DesktopAction action) {
    final encoded = jsonEncode(action.toJson());
    final cStr = encoded.toNativeUtf8();
    try {
      return _decodeAndFree(_dispatch(cStr));
    } finally {
      calloc.free(cStr);
    }
  }

  @override
  void setWindowVisible(bool visible) {
    _setVisible(visible ? 1 : 0);
  }

  @override
  void shutdown() {
    _shutdown();
  }
}
