import 'package:flutter/services.dart';

/// Lightweight `MethodChannel('mygiga/window')` bridge to `FlutterWindow` in C++.
class WindowChannel {
  const WindowChannel();

  static const MethodChannel _channel = MethodChannel('mygiga/window');

  Future<void> show() async {
    try {
      await _channel.invokeMethod<void>('show');
    } on MissingPluginException {
      // No-op in headless widget tests.
    }
  }

  Future<void> hideToTray() async {
    try {
      await _channel.invokeMethod<void>('hideToTray');
    } on MissingPluginException {
      // No-op in headless widget tests.
    }
  }

  Future<void> quit() async {
    try {
      await _channel.invokeMethod<void>('quit');
    } on MissingPluginException {
      // No-op in headless widget tests.
    }
  }

  Future<void> startDrag() async {
    try {
      await _channel.invokeMethod<void>('startDrag');
    } on MissingPluginException {
      // No-op in headless widget tests.
    }
  }

  Future<({bool visible, bool focused})> getWindowState() async {
    try {
      final res =
          await _channel.invokeMapMethod<String, dynamic>('getWindowState');
      if (res != null) {
        return (
          visible: res['visible'] as bool? ?? true,
          focused: res['focused'] as bool? ?? true,
        );
      }
    } on MissingPluginException {
      // Headless widget tests treat the test surface as visible and focused.
    }
    return (visible: true, focused: true);
  }
}
