// ignore: deprecated_member_use
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:mygiga_desktop/bridge/fake_desktop_backend.dart';
import 'package:mygiga_desktop/main.dart';
import 'package:mygiga_desktop/models/desktop_action.dart';
import 'package:mygiga_desktop/models/desktop_enums.dart';
import 'package:mygiga_desktop/models/desktop_snapshot.dart';
import 'package:mygiga_desktop/ui/widgets/fan_curve_canvas.dart';

void main() {
  Future<void> pumpApp(
    WidgetTester tester,
    FakeDesktopBackend backend, {
    Size viewport = const Size(920, 650),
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

    try {
      await tester.pumpWidget(MyGigaDesktopApp.withBackend(backend));
      await tester.pumpAndSettle();
    } finally {
      FlutterError.onError = previousOnError;
    }
    expect(errors, isEmpty);
  }

  testWidgets('all 5 views render cleanly in EN & FR and Light & Dark themes',
      (tester) async {
    for (final lang in [Language.en, Language.fr]) {
      for (final theme in [ThemePreference.light, ThemePreference.dark]) {
        final backend = FakeDesktopBackend(
          initial: FakeDesktopBackend.createDefaultSnapshot(
            language: lang,
            themePreference: theme,
            gpuSleeping: true,
          ),
        );
        await pumpApp(tester, backend);

        // Home view: D3cold Eco Sleep text present.
        expect(
          find.text(lang == Language.fr ? 'Veille Eco' : 'Eco Sleep'),
          findsOneWidget,
        );

        // Navigate across all 5 NavigationRail destinations.
        final railLabels = lang == Language.fr
            ? ['Ventilation', 'Overclock', 'Pilotes', 'Système', 'Accueil']
            : ['Cooling', 'Overclock', 'Drivers', 'System', 'Home'];

        for (final label in railLabels) {
          await tester.tap(find.text(label).first);
          await tester.pumpAndSettle();
        }
      }
    }
  });

  testWidgets('Home view mode mutual exclusion, display Hz & battery limit',
      (tester) async {
    final backend = FakeDesktopBackend();
    await pumpApp(tester, backend);

    // Enable Smart Auto -> disables manual curve.
    await tester.tap(find.byType(Switch).first);
    await tester.pumpAndSettle();
    expect(backend.getSnapshot().config.smartAutoFan, isTrue);

    // Switch to Turbo mode.
    await tester.tap(find.text('Turbo'));
    await tester.pumpAndSettle();
    expect(backend.getSnapshot().activeMode, PerfMode.turboMax);

    // Switch display to 60 Hz.
    await tester.tap(find.text('60 Hz'));
    await tester.pumpAndSettle();
    expect(backend.getSnapshot().telemetry.display?.currentHz, 60);

    // Switch battery health to 60% Desktop.
    await tester.tap(find.text('60% Desktop'));
    await tester.pumpAndSettle();
    expect(
        backend.getSnapshot().config.batteryLimit, BatteryLimitChoice.desktop60);
  });

  testWidgets('Cooling view fan curve canvas enforces safety floor on drag',
      (tester) async {
    final backend = FakeDesktopBackend(
      initial: FakeDesktopBackend.createDefaultSnapshot(
        activeTab: NavTab.ventilation,
      ),
    );
    await pumpApp(tester, backend);

    // Enable manual fan curve.
    await tester.tap(find.byType(Switch).first);
    await tester.pumpAndSettle();
    expect(backend.getSnapshot().config.manualCurve.enabled, isTrue);

    // Switch to Fan 2 (GPU).
    await tester.tap(find.text('Fan 2 (GPU)'));
    await tester.pumpAndSettle();
    expect(backend.getSnapshot().config.manualCurve.linkedFans, isFalse);
    expect(backend.getSnapshot().editingFan, EditingFanTarget.gpuFan2);

    // Drag the 85C control point sharply downward and verify safety floor (>= 80% at >= 85C).
    final canvasFinder = find.byType(FanCurveCanvas);
    final rect = tester.getRect(canvasFinder);
    // Point index 4 in gaming preset is [85, 90] -> x ~ 85/100 along plot.
    final p85 = Offset(rect.left + rect.width * 0.78, rect.top + rect.height * 0.20);
    await tester.dragFrom(p85, const Offset(0, 160));
    await tester.pumpAndSettle();

    final gpuPts = backend.getSnapshot().config.manualCurve.gpuPoints;
    for (final pt in gpuPts) {
      if (pt[0] >= 90) {
        expect(pt[1], 100);
      } else if (pt[0] >= 85) {
        expect(pt[1], greaterThanOrEqualTo(80));
      }
    }
  });

  testWidgets('Overclocking & Drivers views dispatch actions cleanly',
      (tester) async {
    final backend = FakeDesktopBackend(
      initial: FakeDesktopBackend.createDefaultSnapshot(
        activeTab: NavTab.overclocking,
      ),
    );
    await pumpApp(tester, backend);

    await tester.tap(find.text('Aggressive'));
    await tester.pumpAndSettle();
    expect(backend.getSnapshot().activeCpuBoost, CpuBoostChoice.aggressive);

    await tester.ensureVisible(find.text('Apply'));
    await tester.tap(find.text('Apply'));
    await tester.pumpAndSettle();
    expect(backend.getSnapshot().statusMsg, contains('applied'));

    // Let the floating SnackBar dismiss before tapping the button underneath.
    await tester.pump(const Duration(seconds: 4));
    await tester.pumpAndSettle();
    await tester.ensureVisible(find.text('Factory Defaults (Stock)'));
    await tester.tap(find.text('Factory Defaults (Stock)'));
    await tester.pumpAndSettle();
    expect(backend.getSnapshot().config.overclock.gpuCoreOffsetMhz, 0);

    // Navigate to Drivers tab.
    await tester.tap(find.text('Drivers').first);
    await tester.pumpAndSettle();
    expect(find.text('NVIDIA GeForce RTX 5060 Laptop GPU'), findsOneWidget);
    expect(find.text('Intel(R) UHD Graphics'), findsOneWidget);
    expect(find.text('Download & Install'), findsOneWidget);
  });

  testWidgets('UpdateDialog postpone & UpdateScreen overlay render cleanly',
      (tester) async {
    final backend = FakeDesktopBackend(
      initial: FakeDesktopBackend.createDefaultSnapshot(
        updaterOverride: const UpdaterSnapshotDto(
          channel: ReleaseChannel.release,
          checking: false,
          statusKind: 'available',
          statusSummary: 'Update v2.1.0',
          available: AvailableUpdateDto(
            version: '2.1.0',
            notes: '- Faster EC polling\n- Material Design 3 Espresso polish',
            pubDate: '2026-12-20',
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
      ),
    );
    await pumpApp(tester, backend);

    expect(find.text('Update available: v2.0.0 → v2.1.0'), findsOneWidget);

    // Selecting "Skip this version" disables autoInstallOnDue.
    backend.dispatch(DesktopAction.updaterSetAutoInstall(true));
    await tester.tap(find.text('Skip this version'));
    await tester.pumpAndSettle();
    expect(backend.getSnapshot().updater.autoInstallOnDue, isFalse);

    // Click Update now -> opens fullscreen #050507 UpdateScreen overlay.
    await tester.tap(find.text('Update now'));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 100));
    expect(find.text('Updating MyGiga to v2.1.0'), findsOneWidget);
    expect(find.byKey(const Key('update_screen_drag_strip')), findsOneWidget);
  });
}
