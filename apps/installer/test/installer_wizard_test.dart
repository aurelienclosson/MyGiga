/// Comprehensive Material Design 3 widget tests for the MyGiga Installer & Uninstaller.
library;

// ignore: deprecated_member_use
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:mygiga_installer/bridge/installer_backend.dart';
import 'package:mygiga_installer/bridge/window_channel.dart';
import 'package:mygiga_installer/l10n/installer_strings.dart';
import 'package:mygiga_installer/theme/espresso_theme.dart';
import 'package:mygiga_installer/ui/installer_app.dart';

class _RecordingWindowControl extends InstallerWindowControl {
  _RecordingWindowControl();

  int closeCalls = 0;
  final List<String> titles = <String>[];

  @override
  Future<void> close() async {
    closeCalls++;
  }

  @override
  Future<void> setTitle(String title) async {
    titles.add(title);
  }
}

void _configureInstallerViewport(WidgetTester tester) {
  tester.view.devicePixelRatio = 1.0;
  tester.view.physicalSize = const Size(560, 496);
  addTearDown(() {
    tester.view.resetPhysicalSize();
    tester.view.resetDevicePixelRatio();
  });
}

InstallerConfigSnapshot _makeConfig({
  InstallerMode mode = InstallerMode.install,
  ThemePreference theme = ThemePreference.light,
  AppLanguage lang = AppLanguage.en,
  bool hasExistingInstall = false,
}) {
  return InstallerConfigSnapshot(
    mode: mode,
    installDir: r'C:\Program Files\MyGiga',
    uninstallTargetDir: r'C:\Program Files\MyGiga',
    hasExistingInstall: hasExistingInstall,
    isAdmin: true,
    windowsLightTheme: true,
    theme: theme,
    lang: lang,
    screenshotMode: true,
    payloadPath: r'C:\Temp\MyGiga_payload.mgpk',
    completionFlag: mode == InstallerMode.uninstall
        ? r'C:\Temp\uninstall_done.flag'
        : null,
    installerExe: r'C:\Temp\MyGiga-Setup.exe',
    appVersion: '2.0.0',
    shortcutsDefault: true,
    launchDefault: true,
  );
}

void main() {
  testWidgets(
    'Install wizard renders in EN/FR and Light/Dark Espresso themes with zero overflow at 560x496',
    (WidgetTester tester) async {
      _configureInstallerViewport(tester);
      final backend = FakeInstallerBackend(
        initialConfig: _makeConfig(
          theme: ThemePreference.light,
          lang: AppLanguage.en,
          hasExistingInstall: true,
        ),
      );
      final windowControl = _RecordingWindowControl();

      await tester.pumpWidget(
        MyGigaInstallerApp(
          backend: backend,
          initialConfig: backend.initState(const <String>[]),
          windowControl: windowControl,
        ),
      );
      await tester.pumpAndSettle();

      // Verify English default copy and Espresso Light color tokens.
      expect(find.text('Install MyGiga'), findsNWidgets(2));
      expect(find.text('Gigabyte Gaming A16  •  v2.0.0'), findsOneWidget);
      expect(find.text('Create a Start Menu shortcut'), findsOneWidget);
      expect(find.text('Create a Desktop shortcut'), findsOneWidget);
      expect(find.text('Launch MyGiga after installation'), findsOneWidget);
      expect(windowControl.titles.last, 'MyGiga Setup');

      final Scaffold lightScaffold = tester.widget<Scaffold>(
        find.byType(Scaffold),
      );
      expect(
        Theme.of(
          tester.element(find.byWidget(lightScaffold)),
        ).colorScheme.surface,
        EspressoTheme.lightColorScheme.surface,
      );

      // Toggle language to French.
      await tester.tap(find.byKey(const Key('language_toggle_button')));
      await tester.pumpAndSettle();

      expect(find.text('Installer MyGiga'), findsNWidgets(2));
      expect(
        find.text('Créer un raccourci dans le menu Démarrer'),
        findsOneWidget,
      );
      expect(find.text('Créer un raccourci sur le Bureau'), findsOneWidget);
      expect(
        find.text("Lancer MyGiga après l'installation"),
        findsOneWidget,
      );
      expect(windowControl.titles.last, 'Installation de MyGiga');

      // Cycle theme to Dark Espresso.
      await tester.tap(find.byKey(const Key('theme_cycle_button')));
      await tester.pumpAndSettle();

      final Scaffold darkScaffold = tester.widget<Scaffold>(
        find.byType(Scaffold),
      );
      expect(
        Theme.of(
          tester.element(find.byWidget(darkScaffold)),
        ).colorScheme.surface,
        EspressoTheme.darkColorScheme.surface,
      );
      expect(
        Theme.of(
          tester.element(find.byWidget(darkScaffold)),
        ).colorScheme.primary,
        EspressoTheme.darkColorScheme.primary,
      );
      expect(backend.persistedPrefs, isNotEmpty);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'Install wizard handles Browse, switch toggles, progress polling, and Finish close',
    (WidgetTester tester) async {
      _configureInstallerViewport(tester);
      final backend = FakeInstallerBackend(
        initialConfig: _makeConfig(),
        browseResult: r'D:\Apps',
        progressScript: const <InstallerProgressSnapshot>[
          InstallerProgressSnapshot(
            phase: ProgressPhase.running,
            percent: 0.45,
            steps: <String>[
              'Verifying MyGiga release payload integrity...',
              'Extracting MyGiga runtime (18.40 MB)...',
            ],
            error: null,
            done: false,
            success: false,
            installDir: r'D:\Apps\MyGiga',
            summary: null,
          ),
          InstallerProgressSnapshot(
            phase: ProgressPhase.success,
            percent: 1.0,
            steps: <String>[
              'Verifying MyGiga release payload integrity...',
              'Extracting MyGiga runtime (18.40 MB)...',
              'MyGiga installation completed successfully.',
            ],
            error: null,
            done: true,
            success: true,
            installDir: r'D:\Apps\MyGiga',
            summary: r'MyGiga 2.0.0 has been installed in D:\Apps\MyGiga',
          ),
        ],
      );
      final windowControl = _RecordingWindowControl();

      await tester.pumpWidget(
        MyGigaInstallerApp(
          backend: backend,
          initialConfig: backend.initState(const <String>[]),
          windowControl: windowControl,
        ),
      );
      await tester.pumpAndSettle();

      // Browse folder updates TextField with auto-appended \MyGiga.
      await tester.tap(find.byKey(const Key('browse_folder_button')));
      await tester.pumpAndSettle();
      final TextField field = tester.widget<TextField>(
        find.byKey(const Key('folder_path_field')),
      );
      expect(field.controller?.text, r'D:\Apps\MyGiga');

      // Toggle Desktop shortcut and Launch switches off.
      await tester.tap(find.byKey(const Key('switch_desktop')));
      await tester.tap(find.byKey(const Key('switch_launch_after')));
      await tester.pumpAndSettle();

      // Start installation.
      await tester.tap(find.byKey(const Key('primary_action_button')));
      await tester.pump();

      expect(backend.startedRequests, hasLength(1));
      final req = backend.startedRequests.single;
      expect(req.mode, InstallerMode.install);
      expect(req.installDir, r'D:\Apps\MyGiga');
      expect(req.startMenuShortcut, isTrue);
      expect(req.desktopShortcut, isFalse);
      expect(req.launchAfterInstall, isFalse);

      // Running state renders percentage and disabled Working button.
      expect(find.byKey(const Key('working_button')), findsOneWidget);
      expect(find.text('45%'), findsOneWidget);

      // Advance periodic timer to complete polling.
      await tester.pump(const Duration(milliseconds: 80));
      await tester.pumpAndSettle();

      expect(find.text('Installation complete'), findsOneWidget);
      expect(find.text('100%'), findsOneWidget);
      expect(
        find.text(r'MyGiga 2.0.0 has been installed in D:\Apps\MyGiga'),
        findsOneWidget,
      );
      expect(find.byKey(const Key('finish_button')), findsOneWidget);

      await tester.tap(find.byKey(const Key('finish_button')));
      await tester.pumpAndSettle();
      expect(windowControl.closeCalls, 1);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'Uninstall wizard renders EN/FR, purge switch, and handles error -> retry -> close',
    (WidgetTester tester) async {
      _configureInstallerViewport(tester);
      final backend = FakeInstallerBackend(
        initialConfig: _makeConfig(
          mode: InstallerMode.uninstall,
          theme: ThemePreference.dark,
          lang: AppLanguage.en,
        ),
        progressScript: const <InstallerProgressSnapshot>[
          InstallerProgressSnapshot(
            phase: ProgressPhase.error,
            percent: 0.30,
            steps: <String>[
              r'Inspecting installation in C:\Program Files\MyGiga...',
              'Stopping running MyGiga processes...',
            ],
            error: 'Access denied removing MyGiga.exe',
            done: true,
            success: false,
            installDir: r'C:\Program Files\MyGiga',
            summary: null,
          ),
        ],
      );
      final windowControl = _RecordingWindowControl();

      await tester.pumpWidget(
        MyGigaInstallerApp(
          backend: backend,
          initialConfig: backend.initState(const <String>['--uninstall']),
          windowControl: windowControl,
        ),
      );
      await tester.pumpAndSettle();

      expect(find.text('Uninstall MyGiga'), findsNWidgets(2));
      expect(
        find.text('Also delete saved profiles and fan curves'),
        findsOneWidget,
      );
      expect(find.text('Uninstallation scope'), findsOneWidget);
      expect(windowControl.titles.last, 'MyGiga Uninstaller');

      // Toggle purge config switch and switch to French.
      await tester.tap(find.byKey(const Key('switch_purge_config')));
      await tester.tap(find.byKey(const Key('language_toggle_button')));
      await tester.pumpAndSettle();

      expect(find.text('Désinstaller MyGiga'), findsNWidgets(2));
      expect(
        find.text('Supprimer aussi les profils et courbes enregistrés'),
        findsOneWidget,
      );
      expect(find.text('Portée de la désinstallation'), findsOneWidget);
      expect(windowControl.titles.last, 'Désinstallation de MyGiga');

      // Start uninstall -> hits error script immediately on initial poll.
      await tester.tap(find.byKey(const Key('primary_action_button')));
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 50));

      expect(backend.startedRequests.single.mode, InstallerMode.uninstall);
      expect(backend.startedRequests.single.purgeConfig, isTrue);
      expect(find.byKey(const Key('progress_error_banner')), findsOneWidget);
      expect(find.text('Échec de l\'opération'), findsOneWidget);
      expect(find.byKey(const Key('retry_button')), findsOneWidget);
      expect(find.byKey(const Key('close_error_button')), findsOneWidget);

      // Retry returns to idle configure screen.
      await tester.tap(find.byKey(const Key('retry_button')));
      await tester.pumpAndSettle();
      expect(find.byKey(const Key('switch_purge_config')), findsOneWidget);

      // Cancel closes the window cleanly.
      await tester.tap(find.byKey(const Key('cancel_button')));
      await tester.pumpAndSettle();
      expect(windowControl.closeCalls, 1);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'Empty install directory shows validation SnackBar without starting worker',
    (WidgetTester tester) async {
      _configureInstallerViewport(tester);
      final backend = FakeInstallerBackend(initialConfig: _makeConfig());

      await tester.pumpWidget(
        MyGigaInstallerApp(
          backend: backend,
          initialConfig: backend.initState(const <String>[]),
          windowControl: _RecordingWindowControl(),
        ),
      );
      await tester.pumpAndSettle();

      await tester.enterText(
        find.byKey(const Key('folder_path_field')),
        '   ',
      );
      await tester.tap(find.byKey(const Key('primary_action_button')));
      await tester.pump();

      expect(backend.startedRequests, isEmpty);
      expect(
        find.text('Please choose a valid folder path.'),
        findsOneWidget,
      );
      expect(tester.takeException(), isNull);
    },
  );
}
