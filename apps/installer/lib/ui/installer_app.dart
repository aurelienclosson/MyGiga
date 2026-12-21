/// Root MaterialApp shell for the MyGiga Installer & Uninstaller.
library;

// ignore: deprecated_member_use
import 'package:flutter/material.dart';

import '../bridge/installer_backend.dart';
import '../bridge/window_channel.dart';
import '../l10n/installer_strings.dart';
import '../theme/espresso_theme.dart';
import 'installer_wizard_page.dart';

/// Top-level application widget managing Espresso Light/Dark/System theme and EN/FR language.
class MyGigaInstallerApp extends StatefulWidget {
  const MyGigaInstallerApp({
    super.key,
    required this.backend,
    required this.initialConfig,
    this.windowControl = const InstallerWindowControl(),
  });

  final InstallerBackend backend;
  final InstallerConfigSnapshot initialConfig;
  final InstallerWindowControl windowControl;

  @override
  State<MyGigaInstallerApp> createState() => _MyGigaInstallerAppState();
}

class _MyGigaInstallerAppState extends State<MyGigaInstallerApp> {
  late ThemePreference _themePreference;
  late AppLanguage _language;

  @override
  void initState() {
    super.initState();
    _themePreference = widget.initialConfig.theme;
    _language = widget.initialConfig.lang;
  }

  ThemeMode get _materialThemeMode {
    switch (_themePreference) {
      case ThemePreference.light:
        return ThemeMode.light;
      case ThemePreference.dark:
        return ThemeMode.dark;
      case ThemePreference.system:
        return ThemeMode.system;
    }
  }

  void _handleThemeChanged(ThemePreference next) {
    setState(() {
      _themePreference = next;
    });
    widget.backend.persistPrefs(
      theme: next,
      screenshotMode: widget.initialConfig.screenshotMode,
    );
  }

  void _handleLanguageChanged(AppLanguage next) {
    setState(() {
      _language = next;
    });
    widget.backend.persistPrefs(
      lang: next,
      screenshotMode: widget.initialConfig.screenshotMode,
    );
  }

  @override
  Widget build(BuildContext context) {
    final strings = InstallerStrings.of(_language);
    final bool isUninstall =
        widget.initialConfig.mode == InstallerMode.uninstall;

    return MaterialApp(
      debugShowCheckedModeBanner: false,
      title: strings.windowTitle(isUninstall: isUninstall),
      theme: EspressoTheme.buildTheme(EspressoTheme.lightColorScheme),
      darkTheme: EspressoTheme.buildTheme(EspressoTheme.darkColorScheme),
      themeMode: _materialThemeMode,
      home: InstallerWizardPage(
        backend: widget.backend,
        initialConfig: widget.initialConfig,
        language: _language,
        themePreference: _themePreference,
        windowControl: widget.windowControl,
        onLanguageChanged: _handleLanguageChanged,
        onThemeChanged: _handleThemeChanged,
      ),
    );
  }
}
