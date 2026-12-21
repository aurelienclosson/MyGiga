/// Main Material Design 3 wizard page for the MyGiga Installer & Uninstaller.
library;

import 'dart:async';

// ignore: deprecated_member_use
import 'package:flutter/material.dart';

import '../bridge/installer_backend.dart';
import '../bridge/window_channel.dart';
import '../l10n/installer_strings.dart';
import 'wizard_cards.dart';

/// Compact 560x496 Material Design 3 Espresso wizard view.
class InstallerWizardPage extends StatefulWidget {
  const InstallerWizardPage({
    super.key,
    required this.backend,
    required this.initialConfig,
    required this.language,
    required this.themePreference,
    required this.windowControl,
    required this.onLanguageChanged,
    required this.onThemeChanged,
  });

  final InstallerBackend backend;
  final InstallerConfigSnapshot initialConfig;
  final AppLanguage language;
  final ThemePreference themePreference;
  final InstallerWindowControl windowControl;
  final ValueChanged<AppLanguage> onLanguageChanged;
  final ValueChanged<ThemePreference> onThemeChanged;

  @override
  State<InstallerWizardPage> createState() => _InstallerWizardPageState();
}

class _InstallerWizardPageState extends State<InstallerWizardPage> {
  late final TextEditingController _pathController;
  final ScrollController _logScrollController = ScrollController();

  late bool _startMenuShortcut;
  late bool _desktopShortcut;
  late bool _launchAfterInstall;
  bool _purgeConfig = false;
  bool _isBrowsing = false;
  InstallerProgressSnapshot _progress = InstallerProgressSnapshot.idle();
  Timer? _pollTimer;

  bool get _isUninstall => widget.initialConfig.mode == InstallerMode.uninstall;
  bool get _isIdle => _progress.phase == ProgressPhase.idle;
  bool get _isRunning => _progress.phase == ProgressPhase.running;

  @override
  void initState() {
    super.initState();
    final initialDir = _isUninstall
        ? widget.initialConfig.uninstallTargetDir
        : widget.initialConfig.installDir;
    _pathController = TextEditingController(text: initialDir);
    _startMenuShortcut = widget.initialConfig.shortcutsDefault;
    _desktopShortcut = widget.initialConfig.shortcutsDefault;
    _launchAfterInstall = widget.initialConfig.launchDefault;
    _syncWindowTitle();
  }

  @override
  void didUpdateWidget(covariant InstallerWizardPage oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.language != widget.language) {
      _syncWindowTitle();
    }
  }

  @override
  void dispose() {
    _pollTimer?.cancel();
    _pathController.dispose();
    _logScrollController.dispose();
    super.dispose();
  }

  void _syncWindowTitle() {
    final strings = InstallerStrings.of(widget.language);
    widget.windowControl.setTitle(
      strings.windowTitle(isUninstall: _isUninstall),
    );
  }

  void _showSnackBar(String message, {bool isError = false}) {
    if (!mounted) {
      return;
    }
    final colorScheme = Theme.of(context).colorScheme;
    ScaffoldMessenger.of(context)
      ..hideCurrentSnackBar()
      ..showSnackBar(
        SnackBar(
          showCloseIcon: true,
          closeIconColor: isError
              ? colorScheme.onErrorContainer
              : colorScheme.onInverseSurface,
          content: Text(
            message,
            style: TextStyle(
              color: isError
                  ? colorScheme.onErrorContainer
                  : colorScheme.onInverseSurface,
            ),
          ),
          backgroundColor: isError
              ? colorScheme.errorContainer
              : colorScheme.inverseSurface,
        ),
      );
  }

  Future<void> _handleBrowse() async {
    if (!_isIdle || _isBrowsing) {
      return;
    }
    setState(() => _isBrowsing = true);
    try {
      final selected = await widget.backend.browseFolder(
        _pathController.text.trim(),
        isUninstall: _isUninstall,
      );
      if (!mounted) {
        return;
      }
      if (selected != null && selected.trim().isNotEmpty) {
        setState(() {
          _pathController.text = selected;
        });
      }
    } finally {
      if (mounted) {
        setState(() => _isBrowsing = false);
      }
    }
  }

  void _startAction() {
    if (mounted) {
      ScaffoldMessenger.of(context).hideCurrentSnackBar();
    }
    final strings = InstallerStrings.of(widget.language);
    final dir = _pathController.text.trim();
    if (dir.isEmpty) {
      _showSnackBar(strings.invalidFolderMessage, isError: true);
      return;
    }

    final req = InstallerActionRequest(
      mode: widget.initialConfig.mode,
      installDir: dir,
      startMenuShortcut: _startMenuShortcut,
      desktopShortcut: _desktopShortcut,
      launchAfterInstall: _launchAfterInstall,
      purgeConfig: _purgeConfig,
      lang: widget.language,
      payloadPath: widget.initialConfig.payloadPath,
      completionFlag: widget.initialConfig.completionFlag,
      installerExe: widget.initialConfig.installerExe,
    );

    final rc = widget.backend.startAction(req);
    if (rc == 0) {
      setState(() {
        _progress = InstallerProgressSnapshot(
          phase: ProgressPhase.running,
          percent: _isUninstall ? 0.06 : 0.04,
          steps: <String>[strings.preparingStep],
          error: null,
          done: false,
          success: false,
          installDir: dir,
          summary: null,
        );
      });
      _pollTimer?.cancel();
      _pollTimer = Timer.periodic(
        const Duration(milliseconds: 60),
        (_) => _pollProgress(),
      );
      _pollProgress();
    } else if (rc == -2) {
      _showSnackBar(strings.alreadyRunningMessage, isError: true);
    } else {
      _showSnackBar(strings.startErrorMessage, isError: true);
    }
  }

  void _pollProgress() {
    final snap = widget.backend.pollProgress();
    if (!mounted) {
      return;
    }
    setState(() {
      _progress = snap;
    });

    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (_logScrollController.hasClients) {
        _logScrollController.jumpTo(
          _logScrollController.position.maxScrollExtent,
        );
      }
    });

    if (snap.done ||
        snap.phase == ProgressPhase.success ||
        snap.phase == ProgressPhase.error) {
      _pollTimer?.cancel();
      _pollTimer = null;
      if (snap.phase == ProgressPhase.error) {
        final strings = InstallerStrings.of(widget.language);
        _showSnackBar(
          snap.error ?? strings.unknownErrorMessage,
          isError: true,
        );
      }
    }
  }

  void _resetForRetry() {
    _pollTimer?.cancel();
    _pollTimer = null;
    if (mounted) {
      ScaffoldMessenger.of(context).hideCurrentSnackBar();
    }
    setState(() {
      _progress = InstallerProgressSnapshot.idle();
    });
  }

  IconData _themeIcon(ThemePreference pref) {
    switch (pref) {
      case ThemePreference.light:
        return Icons.light_mode_rounded;
      case ThemePreference.dark:
        return Icons.dark_mode_rounded;
      case ThemePreference.system:
        return Icons.brightness_auto_rounded;
    }
  }

  @override
  Widget build(BuildContext context) {
    final strings = InstallerStrings.of(widget.language);
    final colorScheme = Theme.of(context).colorScheme;
    final textTheme = Theme.of(context).textTheme;

    return Scaffold(
      body: SafeArea(
        child: Column(
          children: <Widget>[
            _buildTopBar(strings, colorScheme, textTheme),
            const Divider(),
            Expanded(
              child: Padding(
                padding: const EdgeInsets.fromLTRB(16, 12, 16, 12),
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: <Widget>[
                    _buildSubtitleAndThemeBar(strings, colorScheme, textTheme),
                    const SizedBox(height: 10),
                    FolderSelectionCard(
                      strings: strings,
                      isUninstall: _isUninstall,
                      hasExistingInstall:
                          widget.initialConfig.hasExistingInstall,
                      controller: _pathController,
                      enabled: _isIdle,
                      isBrowsing: _isBrowsing,
                      onBrowse: _handleBrowse,
                      onChanged: (_) {},
                    ),
                    const SizedBox(height: 10),
                    Expanded(
                      child: _isIdle
                          ? SingleChildScrollView(
                              child: _isUninstall
                                  ? UninstallOptionsCard(
                                      strings: strings,
                                      purgeConfig: _purgeConfig,
                                      onPurgeConfigChanged: (bool val) {
                                        setState(() => _purgeConfig = val);
                                      },
                                    )
                                  : InstallOptionsCard(
                                      strings: strings,
                                      startMenuShortcut: _startMenuShortcut,
                                      desktopShortcut: _desktopShortcut,
                                      launchAfterInstall: _launchAfterInstall,
                                      onStartMenuChanged: (bool val) {
                                        setState(
                                          () => _startMenuShortcut = val,
                                        );
                                      },
                                      onDesktopChanged: (bool val) {
                                        setState(() => _desktopShortcut = val);
                                      },
                                      onLaunchChanged: (bool val) {
                                        setState(
                                          () => _launchAfterInstall = val,
                                        );
                                      },
                                    ),
                            )
                          : InstallerProgressCard(
                              strings: strings,
                              isUninstall: _isUninstall,
                              progress: _progress,
                              scrollController: _logScrollController,
                            ),
                    ),
                    const SizedBox(height: 12),
                    _buildFooter(strings),
                  ],
                ),
              ),
            ),
          ],
        ),
      ),
    );
  }

  Widget _buildTopBar(
    InstallerStrings strings,
    ColorScheme colorScheme,
    TextTheme textTheme,
  ) {
    return SizedBox(
      height: 64,
      child: Padding(
        padding: const EdgeInsets.symmetric(horizontal: 16),
        child: Row(
          children: <Widget>[
            Container(
              width: 40,
              height: 40,
              decoration: BoxDecoration(
                color: colorScheme.primaryContainer,
                borderRadius: BorderRadius.circular(10),
              ),
              clipBehavior: Clip.antiAlias,
              child: Image.asset(
                'assets/logo.png',
                width: 40,
                height: 40,
                fit: BoxFit.cover,
                errorBuilder: (
                  BuildContext context,
                  Object error,
                  StackTrace? stackTrace,
                ) =>
                    Center(
                  child: Text(
                    'G',
                    style: textTheme.titleMedium?.copyWith(
                      color: colorScheme.onPrimaryContainer,
                      fontWeight: FontWeight.w500,
                    ),
                  ),
                ),
              ),
            ),
            const SizedBox(width: 12),
            Expanded(
              child: Text(
                strings.headerTitle(isUninstall: _isUninstall),
                style: textTheme.titleLarge?.copyWith(
                  color: colorScheme.onSurface,
                  fontWeight: FontWeight.w500,
                ),
                overflow: TextOverflow.ellipsis,
              ),
            ),
            const SizedBox(width: 8),
            Tooltip(
              message: strings.switchLanguageTooltip,
              child: OutlinedButton(
                key: const Key('language_toggle_button'),
                onPressed: _isRunning
                    ? null
                    : () => widget.onLanguageChanged(widget.language.toggled),
                style: OutlinedButton.styleFrom(
                  visualDensity: VisualDensity.compact,
                  minimumSize: const Size(48, 36),
                  padding: const EdgeInsets.symmetric(horizontal: 12),
                ),
                child: Text(widget.language.badgeLabel),
              ),
            ),
            const SizedBox(width: 8),
            IconButton.filledTonal(
              key: const Key('theme_cycle_button'),
              tooltip: strings.cycleThemeTooltip,
              onPressed: () =>
                  widget.onThemeChanged(widget.themePreference.next),
              icon: Icon(_themeIcon(widget.themePreference), size: 20),
            ),
          ],
        ),
      ),
    );
  }

  Widget _buildSubtitleAndThemeBar(
    InstallerStrings strings,
    ColorScheme colorScheme,
    TextTheme textTheme,
  ) {
    return Row(
      children: <Widget>[
        Expanded(
          child: Text(
            '${strings.hardwareSubtitle}  •  v${widget.initialConfig.appVersion}',
            style: textTheme.bodyMedium?.copyWith(
              color: colorScheme.onSurfaceVariant,
            ),
            overflow: TextOverflow.ellipsis,
          ),
        ),
        const SizedBox(width: 8),
        SegmentedButton<ThemePreference>(
          key: const Key('theme_segmented_button'),
          showSelectedIcon: false,
          segments: <ButtonSegment<ThemePreference>>[
            ButtonSegment<ThemePreference>(
              value: ThemePreference.light,
              label: Text(strings.lightThemeLabel),
            ),
            ButtonSegment<ThemePreference>(
              value: ThemePreference.dark,
              label: Text(strings.darkThemeLabel),
            ),
            ButtonSegment<ThemePreference>(
              value: ThemePreference.system,
              label: Text(strings.systemThemeLabel),
            ),
          ],
          selected: <ThemePreference>{widget.themePreference},
          onSelectionChanged: (Set<ThemePreference> selection) {
            if (selection.isNotEmpty) {
              widget.onThemeChanged(selection.first);
            }
          },
        ),
      ],
    );
  }

  Widget _buildFooter(InstallerStrings strings) {
    switch (_progress.phase) {
      case ProgressPhase.idle:
        return Row(
          mainAxisAlignment: MainAxisAlignment.spaceBetween,
          children: <Widget>[
            OutlinedButton(
              key: const Key('cancel_button'),
              onPressed: () => widget.windowControl.close(),
              child: Text(strings.cancelButton),
            ),
            FilledButton(
              key: const Key('primary_action_button'),
              onPressed: _startAction,
              child: Text(
                _isUninstall
                    ? strings.uninstallActionButton
                    : strings.installActionButton,
              ),
            ),
          ],
        );
      case ProgressPhase.running:
        return Row(
          mainAxisAlignment: MainAxisAlignment.end,
          children: <Widget>[
            FilledButton(
              key: const Key('working_button'),
              onPressed: null,
              child: Text(strings.workingButton),
            ),
          ],
        );
      case ProgressPhase.success:
        return Row(
          mainAxisAlignment: MainAxisAlignment.end,
          children: <Widget>[
            FilledButton(
              key: const Key('finish_button'),
              onPressed: () => widget.windowControl.close(),
              child: Text(strings.finishButton),
            ),
          ],
        );
      case ProgressPhase.error:
        return Row(
          mainAxisAlignment: MainAxisAlignment.spaceBetween,
          children: <Widget>[
            OutlinedButton(
              key: const Key('close_error_button'),
              onPressed: () => widget.windowControl.close(),
              child: Text(strings.closeButton),
            ),
            FilledButton(
              key: const Key('retry_button'),
              onPressed: _resetForRetry,
              child: Text(strings.retryButton),
            ),
          ],
        );
    }
  }
}
