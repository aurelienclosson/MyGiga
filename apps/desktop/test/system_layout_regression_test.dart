// ignore: deprecated_member_use
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:mygiga_desktop/bridge/fake_desktop_backend.dart';
import 'package:mygiga_desktop/main.dart';
import 'package:mygiga_desktop/models/desktop_enums.dart';
import 'package:mygiga_desktop/models/desktop_snapshot.dart';

void main() {
  Future<void> pumpSystemWith404(
    WidgetTester tester, {
    required Size viewport,
    required Language language,
    required ThemePreference theme,
    required String errorDetail,
  }) async {
    final errors = <FlutterErrorDetails>[];
    final previousOnError = FlutterError.onError;
    FlutterError.onError = (details) {
      errors.add(details);
    };
    addTearDown(() => FlutterError.onError = previousOnError);

    tester.view.physicalSize = viewport;
    tester.view.devicePixelRatio = 1.0;
    addTearDown(() {
      tester.view.resetPhysicalSize();
      tester.view.resetDevicePixelRatio();
    });

    final statusSummary =
        language == Language.fr ? 'Indisponible (404)' : 'No release (404)';
    final errMessage = language == Language.fr
        ? 'Le serveur CDN a répondu HTTP 404 ($errorDetail)'
        : 'CDN server returned HTTP 404 ($errorDetail)';

    final backend = FakeDesktopBackend(
      initial: FakeDesktopBackend.createDefaultSnapshot(
        language: language,
        themePreference: theme,
        activeTab: NavTab.systeme,
        updaterOverride: UpdaterSnapshotDto(
          channel: ReleaseChannel.release,
          checking: false,
          statusKind: 'error',
          statusSummary: statusSummary,
          httpStatus: 404,
          errorKind: 'http_status',
          errorMessage: errMessage,
          errorDetail: errorDetail,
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
      ),
    );

    try {
      await tester.pumpWidget(MyGigaDesktopApp.withBackend(backend));
      await tester.pumpAndSettle();
    } finally {
      FlutterError.onError = previousOnError;
    }

    expect(
      errors,
      isEmpty,
      reason:
          'Expected zero FlutterError/overflow errors for $viewport / $language / $theme',
    );
  }

  group('System tab R3 card-overlap and HTTP 404 regression', () {
    const short404 =
        'GET /updates/mygiga/release/latest.json?ts=1797807168066';
    const extraLong404 =
        'GET /updates/mygiga/release/latest.json?ts=1797807168066&diagnostic_trace=abcdefghijklmnopqrstuvwxyz0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ_EXTRA_LONG_SEGMENT';

    for (final lang in [Language.en, Language.fr]) {
      for (final theme in [ThemePreference.dark, ThemePreference.light]) {
        for (final size in [const Size(920, 650), const Size(820, 600)]) {
          testWidgets(
            'no card overlap at ${size.width.toInt()}x${size.height.toInt()} ($lang, $theme)',
            (tester) async {
              await pumpSystemWith404(
                tester,
                viewport: size,
                language: lang,
                theme: theme,
                errorDetail: extraLong404,
              );

              final rgbRect =
                  tester.getRect(find.byKey(const Key('system_card_rgb')));
              final gimateRect =
                  tester.getRect(find.byKey(const Key('system_card_gimate')));
              final memoryRect =
                  tester.getRect(find.byKey(const Key('system_card_memory')));
              final updatesRect =
                  tester.getRect(find.byKey(const Key('system_card_updates')));
              final bannerRect =
                  tester.getRect(find.byKey(const Key('updater_error_banner')));

              expect(updatesRect.overlaps(memoryRect), isFalse);
              expect(updatesRect.overlaps(gimateRect), isFalse);
              expect(rgbRect.overlaps(gimateRect), isFalse);

              expect(bannerRect.left >= updatesRect.left, isTrue);
              expect(bannerRect.right <= updatesRect.right, isTrue);
              expect(bannerRect.top >= updatesRect.top, isTrue);
              expect(bannerRect.bottom <= updatesRect.bottom, isTrue);

              expect(
                find.text(lang == Language.fr
                    ? 'Indisponible (404)'
                    : 'No release (404)'),
                findsOneWidget,
              );
              expect(
                find.textContaining('HTTP 404'),
                findsWidgets,
              );
            },
          );
        }

        testWidgets(
          'collapses cleanly to 1 column at 600x720 ($lang, $theme)',
          (tester) async {
            await pumpSystemWith404(
              tester,
              viewport: const Size(600, 720),
              language: lang,
              theme: theme,
              errorDetail: short404,
            );

            final memoryRect =
                tester.getRect(find.byKey(const Key('system_card_memory')));
            final updatesRect =
                tester.getRect(find.byKey(const Key('system_card_updates')));
            expect(updatesRect.overlaps(memoryRect), isFalse);
            expect(updatesRect.top >= memoryRect.bottom, isTrue);
          },
        );
      }
    }
  });
}
