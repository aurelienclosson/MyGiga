/// Win32 window control channel (`mygiga/installer_window`) for title updates and clean close.
library;

import 'package:flutter/services.dart';

/// Abstraction over the Win32 runner method channel for window lifecycle control.
class InstallerWindowControl {
  const InstallerWindowControl({MethodChannel? channel})
      : _channel = channel ?? const MethodChannel('mygiga/installer_window');

  final MethodChannel _channel;

  /// Requests the native Win32 runner window to close cleanly.
  Future<void> close() async {
    try {
      await _channel.invokeMethod<void>('close');
    } on MissingPluginException {
      // Safe no-op in headless widget tests without a native runner host.
    }
  }

  /// Updates the native Win32 window title bar text.
  Future<void> setTitle(String title) async {
    try {
      await _channel.invokeMethod<void>('setTitle', <String, String>{
        'title': title,
      });
    } on MissingPluginException {
      // Safe no-op in headless widget tests without a native runner host.
    }
  }
}
