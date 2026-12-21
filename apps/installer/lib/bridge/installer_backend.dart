/// Domain models, abstract backend interface, and deterministic test fake for the MyGiga Installer.
library;

import 'dart:async';

import '../l10n/installer_strings.dart';

/// Wizard operation mode.
enum InstallerMode {
  install('install'),
  uninstall('uninstall');

  const InstallerMode(this.wireValue);
  final String wireValue;

  static InstallerMode fromWire(String? raw) {
    return raw?.trim().toLowerCase() == 'uninstall' ? uninstall : install;
  }
}

/// User theme selection matching Rust `ThemePreference`.
enum ThemePreference {
  light('light'),
  dark('dark'),
  system('system');

  const ThemePreference(this.wireValue);
  final String wireValue;

  ThemePreference get next {
    switch (this) {
      case ThemePreference.light:
        return ThemePreference.dark;
      case ThemePreference.dark:
        return ThemePreference.system;
      case ThemePreference.system:
        return ThemePreference.light;
    }
  }

  static ThemePreference fromWire(String? raw) {
    switch (raw?.trim().toLowerCase()) {
      case 'light':
        return ThemePreference.light;
      case 'dark':
        return ThemePreference.dark;
      case 'system':
      default:
        return ThemePreference.system;
    }
  }
}

/// Execution phase matching Rust `InstallerProgressSnapshot.phase`.
enum ProgressPhase {
  idle,
  running,
  success,
  error;

  static ProgressPhase fromWire(String? raw) {
    switch (raw?.trim().toLowerCase()) {
      case 'running':
        return ProgressPhase.running;
      case 'success':
        return ProgressPhase.success;
      case 'error':
        return ProgressPhase.error;
      case 'idle':
      default:
        return ProgressPhase.idle;
    }
  }
}

/// Initial configuration snapshot returned by `mygiga_installer_init_state`.
class InstallerConfigSnapshot {
  const InstallerConfigSnapshot({
    required this.mode,
    required this.installDir,
    required this.uninstallTargetDir,
    required this.hasExistingInstall,
    required this.isAdmin,
    required this.windowsLightTheme,
    required this.theme,
    required this.lang,
    required this.screenshotMode,
    required this.payloadPath,
    required this.completionFlag,
    required this.installerExe,
    required this.appVersion,
    required this.shortcutsDefault,
    required this.launchDefault,
  });

  final InstallerMode mode;
  final String installDir;
  final String uninstallTargetDir;
  final bool hasExistingInstall;
  final bool isAdmin;
  final bool windowsLightTheme;
  final ThemePreference theme;
  final AppLanguage lang;
  final bool screenshotMode;
  final String? payloadPath;
  final String? completionFlag;
  final String? installerExe;
  final String appVersion;
  final bool shortcutsDefault;
  final bool launchDefault;

  factory InstallerConfigSnapshot.fromJson(Map<String, dynamic> json) {
    return InstallerConfigSnapshot(
      mode: InstallerMode.fromWire(json['mode'] as String?),
      installDir: (json['install_dir'] as String?) ?? r'C:\Program Files\MyGiga',
      uninstallTargetDir:
          (json['uninstall_target_dir'] as String?) ?? r'C:\Program Files\MyGiga',
      hasExistingInstall: (json['has_existing_install'] as bool?) ?? false,
      isAdmin: (json['is_admin'] as bool?) ?? false,
      windowsLightTheme: (json['windows_light_theme'] as bool?) ?? true,
      theme: ThemePreference.fromWire(json['theme'] as String?),
      lang: AppLanguage.fromConfig(json['lang'] as String?),
      screenshotMode: (json['screenshot_mode'] as bool?) ?? false,
      payloadPath: json['payload_path'] as String?,
      completionFlag: json['completion_flag'] as String?,
      installerExe: json['installer_exe'] as String?,
      appVersion: (json['app_version'] as String?) ?? '2.1.0',
      shortcutsDefault: (json['shortcuts_default'] as bool?) ?? true,
      launchDefault: (json['launch_default'] as bool?) ?? true,
    );
  }
}

/// Request payload serialized to `mygiga_installer_start_action`.
class InstallerActionRequest {
  const InstallerActionRequest({
    required this.mode,
    required this.installDir,
    this.startMenuShortcut = true,
    this.desktopShortcut = true,
    this.launchAfterInstall = true,
    this.purgeConfig = false,
    required this.lang,
    this.payloadPath,
    this.completionFlag,
    this.installerExe,
  });

  final InstallerMode mode;
  final String installDir;
  final bool startMenuShortcut;
  final bool desktopShortcut;
  final bool launchAfterInstall;
  final bool purgeConfig;
  final AppLanguage lang;
  final String? payloadPath;
  final String? completionFlag;
  final String? installerExe;

  Map<String, dynamic> toJson() {
    return <String, dynamic>{
      'mode': mode.wireValue,
      'install_dir': installDir,
      'start_menu_shortcut': startMenuShortcut,
      'desktop_shortcut': desktopShortcut,
      'launch_after_install': launchAfterInstall,
      'purge_config': purgeConfig,
      'lang': lang.configCode,
      if (payloadPath != null && payloadPath!.isNotEmpty)
        'payload_path': payloadPath,
      if (completionFlag != null && completionFlag!.isNotEmpty)
        'completion_flag': completionFlag,
      if (installerExe != null && installerExe!.isNotEmpty)
        'installer_exe': installerExe,
    };
  }
}

/// Progress snapshot returned by `mygiga_installer_poll_progress`.
class InstallerProgressSnapshot {
  const InstallerProgressSnapshot({
    required this.phase,
    required this.percent,
    required this.steps,
    required this.error,
    required this.done,
    required this.success,
    required this.installDir,
    required this.summary,
  });

  final ProgressPhase phase;
  final double percent;
  final List<String> steps;
  final String? error;
  final bool done;
  final bool success;
  final String installDir;
  final String? summary;

  factory InstallerProgressSnapshot.idle() {
    return const InstallerProgressSnapshot(
      phase: ProgressPhase.idle,
      percent: 0.0,
      steps: <String>[],
      error: null,
      done: false,
      success: false,
      installDir: '',
      summary: null,
    );
  }

  factory InstallerProgressSnapshot.fromJson(Map<String, dynamic> json) {
    final rawSteps = json['steps'];
    final parsedSteps = rawSteps is List
        ? rawSteps.map((e) => e.toString()).toList(growable: false)
        : const <String>[];
    final rawPercent = json['percent'];
    final parsedPercent = rawPercent is num ? rawPercent.toDouble() : 0.0;
    return InstallerProgressSnapshot(
      phase: ProgressPhase.fromWire(json['phase'] as String?),
      percent: parsedPercent.clamp(0.0, 1.0),
      steps: parsedSteps,
      error: json['error'] as String?,
      done: (json['done'] as bool?) ?? false,
      success: (json['success'] as bool?) ?? false,
      installDir: (json['install_dir'] as String?) ?? '',
      summary: json['summary'] as String?,
    );
  }
}

/// Abstract backend interface separating the Flutter UI from native FFI calls.
abstract class InstallerBackend {
  /// Initializes installer configuration from CLI arguments.
  InstallerConfigSnapshot initState(List<String> args);

  /// Opens the native folder picker and returns the selected folder, or `null` if cancelled.
  Future<String?> browseFolder(String initialDir, {required bool isUninstall});

  /// Starts an asynchronous install or uninstall operation (`0` = started, `-1` = invalid, `-2` = running).
  int startAction(InstallerActionRequest request);

  /// Polls the current progress snapshot.
  InstallerProgressSnapshot pollProgress();

  /// Persists theme/language preference if host config exists and not in screenshot mode.
  void persistPrefs({
    ThemePreference? theme,
    AppLanguage? lang,
    bool? screenshotMode,
  });
}

/// Deterministic in-memory [InstallerBackend] used by widget tests without host mutation.
class FakeInstallerBackend implements InstallerBackend {
  FakeInstallerBackend({
    InstallerConfigSnapshot? initialConfig,
    this.browseResult,
    List<InstallerProgressSnapshot>? progressScript,
    this.startActionResult = 0,
  })  : _config = initialConfig ??
            const InstallerConfigSnapshot(
              mode: InstallerMode.install,
              installDir: r'C:\Program Files\MyGiga',
              uninstallTargetDir: r'C:\Program Files\MyGiga',
              hasExistingInstall: false,
              isAdmin: true,
              windowsLightTheme: true,
              theme: ThemePreference.system,
              lang: AppLanguage.en,
              screenshotMode: true,
              payloadPath: r'C:\Temp\MyGiga_payload.mgpk',
              completionFlag: null,
              installerExe: r'C:\Temp\MyGiga-Setup.exe',
              appVersion: '2.1.0',
              shortcutsDefault: true,
              launchDefault: true,
            ),
        _progressScript = progressScript ?? const <InstallerProgressSnapshot>[];

  final InstallerConfigSnapshot _config;
  String? browseResult;
  int startActionResult;
  List<InstallerProgressSnapshot> _progressScript;

  int _pollIndex = 0;
  final List<InstallerActionRequest> startedRequests = <InstallerActionRequest>[];
  final List<Map<String, dynamic>> persistedPrefs = <Map<String, dynamic>>[];

  void setProgressScript(List<InstallerProgressSnapshot> script) {
    _progressScript = script;
    _pollIndex = 0;
  }

  @override
  InstallerConfigSnapshot initState(List<String> args) => _config;

  @override
  Future<String?> browseFolder(
    String initialDir, {
    required bool isUninstall,
  }) async {
    final chosen = browseResult;
    if (chosen == null) {
      return null;
    }
    if (!isUninstall &&
        !chosen.toLowerCase().endsWith(r'\mygiga') &&
        !chosen.toLowerCase().endsWith('/mygiga')) {
      return chosen.endsWith(r'\') ? '${chosen}MyGiga' : '$chosen\\MyGiga';
    }
    return chosen;
  }

  @override
  int startAction(InstallerActionRequest request) {
    startedRequests.add(request);
    _pollIndex = 0;
    return startActionResult;
  }

  @override
  InstallerProgressSnapshot pollProgress() {
    if (_progressScript.isEmpty) {
      return InstallerProgressSnapshot.idle();
    }
    final idx = _pollIndex < _progressScript.length
        ? _pollIndex
        : _progressScript.length - 1;
    _pollIndex++;
    return _progressScript[idx];
  }

  @override
  void persistPrefs({
    ThemePreference? theme,
    AppLanguage? lang,
    bool? screenshotMode,
  }) {
    persistedPrefs.add(<String, dynamic>{
      'theme': ?theme?.wireValue,
      'lang': ?lang?.configCode,
      'screenshot_mode': ?screenshotMode,
    });
  }
}
