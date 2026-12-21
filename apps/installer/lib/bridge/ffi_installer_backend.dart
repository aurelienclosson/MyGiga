/// C-ABI FFI implementation of [InstallerBackend] backed by `mygigainstaller.dll`.
library;

import 'dart:convert';
import 'dart:ffi';
import 'dart:io';
import 'dart:isolate';

import 'package:ffi/ffi.dart';

import '../l10n/installer_strings.dart';
import 'installer_backend.dart';

typedef _InitStateNative = Pointer<Utf8> Function(Pointer<Utf8> argsJson);
typedef _InitStateDart = Pointer<Utf8> Function(Pointer<Utf8> argsJson);

typedef _BrowseFolderNative = Pointer<Utf8> Function(
  Pointer<Utf8> initialDir,
  Uint8 isUninstall,
);
typedef _BrowseFolderDart = Pointer<Utf8> Function(
  Pointer<Utf8> initialDir,
  int isUninstall,
);

typedef _StartActionNative = Int32 Function(Pointer<Utf8> requestJson);
typedef _StartActionDart = int Function(Pointer<Utf8> requestJson);

typedef _PollProgressNative = Pointer<Utf8> Function();
typedef _PollProgressDart = Pointer<Utf8> Function();

typedef _PersistPrefsNative = Void Function(Pointer<Utf8> themeJson);
typedef _PersistPrefsDart = void Function(Pointer<Utf8> themeJson);

typedef _FreeStringNative = Void Function(Pointer<Utf8> ptr);
typedef _FreeStringDart = void Function(Pointer<Utf8> ptr);

String _resolveLibraryPath() {
  final exeDir = File(Platform.resolvedExecutable).parent.path;
  final adjacent = '$exeDir${Platform.pathSeparator}mygigainstaller.dll';
  if (File(adjacent).existsSync()) {
    return adjacent;
  }

  // Fallback for local `flutter run` development builds inside `apps/installer/`.
  var probe = Directory.current;
  for (var i = 0; i < 6; i++) {
    final releaseCandidate =
        '${probe.path}${Platform.pathSeparator}target${Platform.pathSeparator}installer_build${Platform.pathSeparator}release${Platform.pathSeparator}mygigainstaller.dll';
    if (File(releaseCandidate).existsSync()) {
      return releaseCandidate;
    }
    final debugCandidate =
        '${probe.path}${Platform.pathSeparator}target${Platform.pathSeparator}installer_build${Platform.pathSeparator}debug${Platform.pathSeparator}mygigainstaller.dll';
    if (File(debugCandidate).existsSync()) {
      return debugCandidate;
    }
    final parent = probe.parent;
    if (parent.path == probe.path) {
      break;
    }
    probe = parent;
  }
  return 'mygigainstaller.dll';
}

String? _runBrowseDialogInIsolate(
  String dllPath,
  String initialDir,
  bool isUninstall,
) {
  final lib = DynamicLibrary.open(dllPath);
  final browse =
      lib.lookupFunction<_BrowseFolderNative, _BrowseFolderDart>(
    'mygiga_installer_browse_folder',
  );
  final freeString = lib.lookupFunction<_FreeStringNative, _FreeStringDart>(
    'mygiga_free_string',
  );

  final dirPtr = initialDir.toNativeUtf8();
  Pointer<Utf8> resultPtr = nullptr;
  try {
    resultPtr = browse(dirPtr, isUninstall ? 1 : 0);
    if (resultPtr == nullptr) {
      return null;
    }
    final raw = resultPtr.toDartString();
    final decoded = jsonDecode(raw) as Map<String, dynamic>;
    return decoded['path'] as String?;
  } finally {
    calloc.free(dirPtr);
    if (resultPtr != nullptr) {
      freeString(resultPtr);
    }
  }
}

/// Production Windows [InstallerBackend] calling `mygigainstaller.dll`.
class FfiInstallerBackend implements InstallerBackend {
  FfiInstallerBackend({String? libraryPath})
      : _libraryPath = libraryPath ?? _resolveLibraryPath() {
    _lib = DynamicLibrary.open(_libraryPath);
    _initState = _lib.lookupFunction<_InitStateNative, _InitStateDart>(
      'mygiga_installer_init_state',
    );
    _startAction = _lib.lookupFunction<_StartActionNative, _StartActionDart>(
      'mygiga_installer_start_action',
    );
    _pollProgress = _lib.lookupFunction<_PollProgressNative, _PollProgressDart>(
      'mygiga_installer_poll_progress',
    );
    _persistPrefs = _lib.lookupFunction<_PersistPrefsNative, _PersistPrefsDart>(
      'mygiga_installer_persist_prefs',
    );
    _freeString = _lib.lookupFunction<_FreeStringNative, _FreeStringDart>(
      'mygiga_free_string',
    );
  }

  final String _libraryPath;
  late final DynamicLibrary _lib;
  late final _InitStateDart _initState;
  late final _StartActionDart _startAction;
  late final _PollProgressDart _pollProgress;
  late final _PersistPrefsDart _persistPrefs;
  late final _FreeStringDart _freeString;

  @override
  InstallerConfigSnapshot initState(List<String> args) {
    final argsPtr = jsonEncode(args).toNativeUtf8();
    Pointer<Utf8> resultPtr = nullptr;
    try {
      resultPtr = _initState(argsPtr);
      if (resultPtr == nullptr) {
        return InstallerConfigSnapshot.fromJson(const <String, dynamic>{});
      }
      final raw = resultPtr.toDartString();
      final decoded = jsonDecode(raw) as Map<String, dynamic>;
      return InstallerConfigSnapshot.fromJson(decoded);
    } finally {
      calloc.free(argsPtr);
      if (resultPtr != nullptr) {
        _freeString(resultPtr);
      }
    }
  }

  @override
  Future<String?> browseFolder(
    String initialDir, {
    required bool isUninstall,
  }) {
    final path = _libraryPath;
    return Isolate.run(
      () => _runBrowseDialogInIsolate(path, initialDir, isUninstall),
    );
  }

  @override
  int startAction(InstallerActionRequest request) {
    final reqPtr = jsonEncode(request.toJson()).toNativeUtf8();
    try {
      return _startAction(reqPtr);
    } finally {
      calloc.free(reqPtr);
    }
  }

  @override
  InstallerProgressSnapshot pollProgress() {
    Pointer<Utf8> resultPtr = nullptr;
    try {
      resultPtr = _pollProgress();
      if (resultPtr == nullptr) {
        return InstallerProgressSnapshot.idle();
      }
      final raw = resultPtr.toDartString();
      final decoded = jsonDecode(raw) as Map<String, dynamic>;
      return InstallerProgressSnapshot.fromJson(decoded);
    } finally {
      if (resultPtr != nullptr) {
        _freeString(resultPtr);
      }
    }
  }

  @override
  void persistPrefs({
    ThemePreference? theme,
    AppLanguage? lang,
    bool? screenshotMode,
  }) {
    final payload = <String, dynamic>{
      'theme': ?theme?.wireValue,
      'lang': ?lang?.configCode,
      'screenshot_mode': ?screenshotMode,
    };
    if (payload.isEmpty) {
      return;
    }
    final ptr = jsonEncode(payload).toNativeUtf8();
    try {
      _persistPrefs(ptr);
    } finally {
      calloc.free(ptr);
    }
  }
}
