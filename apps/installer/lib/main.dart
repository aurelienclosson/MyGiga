/// Production entrypoint for `mygiga_setup_ui.exe`.
library;

// ignore: deprecated_member_use
import 'package:flutter/material.dart';

import 'bridge/ffi_installer_backend.dart';
import 'ui/installer_app.dart';

void main(List<String> args) {
  WidgetsFlutterBinding.ensureInitialized();
  final backend = FfiInstallerBackend();
  final config = backend.initState(args);
  runApp(
    MyGigaInstallerApp(
      backend: backend,
      initialConfig: config,
    ),
  );
}
