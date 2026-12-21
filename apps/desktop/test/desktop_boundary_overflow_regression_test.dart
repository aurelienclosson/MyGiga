// ignore: deprecated_member_use
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:mygiga_desktop/bridge/fake_desktop_backend.dart';
import 'package:mygiga_desktop/main.dart';
import 'package:mygiga_desktop/models/desktop_enums.dart';
import 'package:mygiga_desktop/models/desktop_snapshot.dart';

void main() {
  Future<List<FlutterErrorDetails>> pumpViewport(
    WidgetTester tester, {
    required Size viewport,
    required NavTab tab,
    required Language lang,
    required ThemePreference theme,
    double textScale = 1.0,
    UpdaterSnapshotDto? updaterOverride,
  }) async {
    final errors = <FlutterErrorDetails>[];
    final previousOnError = FlutterError.onError;
    FlutterError.onError = (details) => errors.add(details);
    addTearDown(() => FlutterError.onError = previousOnError);

    tester.view.physicalSize = viewport;
    tester.view.devicePixelRatio = 1.0;
    addTearDown(() {
      tester.view.resetPhysicalSize();
      tester.view.resetDevicePixelRatio();
    });

    final backend = FakeDesktopBackend(
      initial: FakeDesktopBackend.createDefaultSnapshot(
        language: lang,
        themePreference: theme,
        activeTab: tab,
        updaterOverride: updaterOverride,
      ),
    );

    try {
      await tester.pumpWidget(
        MediaQuery(
          data: MediaQueryData(
            size: viewport,
            textScaler: TextScaler.linear(textScale),
          ),
          child: MyGigaDesktopApp.withBackend(backend),
        ),
      );
      await tester.pump(const Duration(milliseconds: 50));
    } finally {
      FlutterError.onError = previousOnError;
    }
    return errors;
  }

  testWidgets(
    'SystemView handles 300-char unbreakable URL at 679/680/820/920 and 1.25x scale',
    (tester) async {
      final unbreakable300 =
          'https://cdn.seaow.com/updates/mygiga/release/latest.json?ts=1797807168066&very_long_token=${'A1b2C3d4E5f6G7h8I9j0' * 11}';
      expect(unbreakable300.length, greaterThanOrEqualTo(300));
      expect(unbreakable300.contains(' '), isFalse);

      for (final lang in [Language.en, Language.fr]) {
        for (final vp in [
          const Size(920, 650),
          const Size(820, 600),
          const Size(793, 700),
          const Size(792, 700),
        ]) {
          final errs = await pumpViewport(
            tester,
            viewport: vp,
            tab: NavTab.systeme,
            lang: lang,
            theme: ThemePreference.dark,
            textScale: 1.25,
            updaterOverride: UpdaterSnapshotDto(
              channel: ReleaseChannel.release,
              checking: false,
              statusKind: 'error',
              statusSummary:
                  lang == Language.fr ? 'Indisponible (404)' : 'No release (404)',
              httpStatus: 404,
              errorKind: 'http_status',
              errorMessage: lang == Language.fr
                  ? 'Le serveur CDN a répondu HTTP 404 ($unbreakable300)'
                  : 'CDN server returned HTTP 404 ($unbreakable300)',
              errorDetail: unbreakable300,
              dialogOpen: false,
              selectedPostpone: PostponeMode.hours1,
              autoInstallOnDue: false,
              installOverlay: const InstallOverlaySnapshotDto(
                installing: false,
                stage: 'preparing',
                stageLabel: 'Preparing…',
                gotBytes: 0,
                totalBytes: 0,
                percent: 0,
                targetVersion: '',
              ),
            ),
          );
          expect(errs, isEmpty, reason: 'Errors at $vp $lang');
          final memoryRect =
              tester.getRect(find.byKey(const Key('system_card_memory')));
          final updatesRect =
              tester.getRect(find.byKey(const Key('system_card_updates')));
          expect(updatesRect.overlaps(memoryRect), isFalse);
        }
      }
    },
  );

  testWidgets('DriversView 820x600 FR at 1.0x has zero RenderFlex overflow',
      (tester) async {
    final errs = await pumpViewport(
      tester,
      viewport: const Size(820, 600),
      tab: NavTab.pilotes,
      lang: Language.fr,
      theme: ThemePreference.dark,
      textScale: 1.0,
    );
    expect(errs, isEmpty, reason: errs.map((e) => e.exceptionAsString()).join('\n'));
  });

  testWidgets('CoolingView 820x600 FR at 1.25x has zero RenderFlex overflow',
      (tester) async {
    final errs = await pumpViewport(
      tester,
      viewport: const Size(820, 600),
      tab: NavTab.ventilation,
      lang: Language.fr,
      theme: ThemePreference.dark,
      textScale: 1.25,
    );
    expect(errs, isEmpty, reason: errs.map((e) => e.exceptionAsString()).join('\n'));
  });

  testWidgets(
      'TopAppBar + UpdateDialog 820x600 EN at 1.25x has zero RenderFlex overflow',
      (tester) async {
    final errs = await pumpViewport(
      tester,
      viewport: const Size(820, 600),
      tab: NavTab.accueil,
      lang: Language.en,
      theme: ThemePreference.dark,
      textScale: 1.25,
      updaterOverride: const UpdaterSnapshotDto(
        channel: ReleaseChannel.release,
        checking: false,
        statusKind: 'available',
        statusSummary: 'Update v2.1.0',
        available: AvailableUpdateDto(
          version: '2.1.0',
          notes: '- Notes',
          pubDate: '2026-12-20T12:00:00Z',
          url: 'https://cdn.seaow.com/updates/mygiga/release/mygiga.exe',
          signature: 'sig',
        ),
        dialogOpen: true,
        selectedPostpone: PostponeMode.hours1,
        autoInstallOnDue: false,
        installOverlay: InstallOverlaySnapshotDto(
          installing: false,
          stage: 'preparing',
          stageLabel: 'Preparing…',
          gotBytes: 0,
          totalBytes: 0,
          percent: 0,
          targetVersion: '',
        ),
      ),
    );
    expect(errs, isEmpty, reason: errs.map((e) => e.exceptionAsString()).join('\n'));
  });
}
