// ignore: deprecated_member_use
import 'package:flutter/material.dart';

import 'bridge/desktop_backend.dart';
import 'bridge/ffi_desktop_backend.dart';
import 'models/desktop_enums.dart';
import 'state/desktop_controller.dart';
import 'theme/espresso_theme.dart';
import 'ui/desktop_shell.dart';

void main() {
  WidgetsFlutterBinding.ensureInitialized();
  final backend = FfiDesktopBackend.open();
  final controller = DesktopController(backend: backend);
  runApp(MyGigaDesktopApp(controller: controller));
}

/// Root Material Design 3 Espresso application widget.
class MyGigaDesktopApp extends StatelessWidget {
  const MyGigaDesktopApp({
    super.key,
    required this.controller,
  });

  factory MyGigaDesktopApp.withBackend(
    DesktopBackend backend, {
    bool enablePolling = false,
  }) {
    return MyGigaDesktopApp(
      controller: DesktopController(
        backend: backend,
        enablePolling: enablePolling,
      ),
    );
  }

  final DesktopController controller;

  @override
  Widget build(BuildContext context) {
    return AnimatedBuilder(
      animation: controller,
      builder: (context, _) {
        final pref = controller.snapshot.themePreference;
        final mode = switch (pref) {
          ThemePreference.light => ThemeMode.light,
          ThemePreference.dark => ThemeMode.dark,
          ThemePreference.system => ThemeMode.system,
        };

        return MaterialApp(
          title: 'MyGiga',
          debugShowCheckedModeBanner: false,
          theme: EspressoTheme.buildTheme(EspressoTheme.lightColorScheme),
          darkTheme: EspressoTheme.buildTheme(EspressoTheme.darkColorScheme),
          themeMode: mode,
          home: DesktopShell(controller: controller),
        );
      },
    );
  }
}
