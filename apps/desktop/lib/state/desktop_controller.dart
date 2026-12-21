import 'dart:async';

import 'package:flutter/foundation.dart';

import '../bridge/desktop_backend.dart';
import '../bridge/window_channel.dart';
import '../models/desktop_action.dart';
import '../models/desktop_snapshot.dart';

/// Application controller holding the reactive [DesktopSnapshot], adaptive polling timer,
/// and Win32 window visibility/focus synchronization.
class DesktopController extends ChangeNotifier {
  DesktopController({
    required DesktopBackend backend,
    WindowChannel windowChannel = const WindowChannel(),
    bool enablePolling = true,
  })  : _backend = backend,
        _windowChannel = windowChannel,
        _snapshot = backend.getSnapshot() {
    _lastSeenActionSeq = _snapshot.actionSeq;
    if (enablePolling) {
      _scheduleNextPoll(const Duration(milliseconds: 450));
    }
  }

  final DesktopBackend _backend;
  final WindowChannel _windowChannel;
  DesktopSnapshot _snapshot;
  Timer? _pollTimer;
  bool _disposed = false;
  bool _pollInFlight = false;
  int _lastSeenActionSeq = 0;

  /// Callback invoked when `actionSeq` advances with a non-empty non-warning `statusMsg`.
  void Function(String message, bool isWarn)? onStatusToast;

  DesktopSnapshot get snapshot => _snapshot;

  WindowChannel get windowChannel => _windowChannel;

  void dispatch(DesktopAction action) {
    if (_disposed) return;
    final next = _backend.dispatch(action);
    _applySnapshot(next);
  }

  Future<void> pollOnce() async {
    if (_disposed || _pollInFlight) return;
    _pollInFlight = true;
    try {
      final winState = await _windowChannel.getWindowState();
      if (_disposed) return;
      final next = _backend.tick(
        windowVisible: winState.visible,
        windowFocused: winState.focused,
      );
      _applySnapshot(next);
    } finally {
      _pollInFlight = false;
    }
  }

  void _applySnapshot(DesktopSnapshot next) {
    _snapshot = next;
    if (next.actionSeq > _lastSeenActionSeq) {
      _lastSeenActionSeq = next.actionSeq;
      if (next.statusMsg.isNotEmpty) {
        onStatusToast?.call(next.statusMsg, next.statusIsWarn);
      }
    }
    notifyListeners();
  }

  void _scheduleNextPoll(Duration delay) {
    _pollTimer?.cancel();
    if (_disposed) return;
    _pollTimer = Timer(delay, () async {
      await pollOnce();
      if (_disposed) return;
      final nextDelay = _snapshot.needsFastPoll
          ? const Duration(milliseconds: 200)
          : _snapshot.hiddenInTray
              ? const Duration(milliseconds: 1200)
              : const Duration(milliseconds: 450);
      _scheduleNextPoll(nextDelay);
    });
  }

  Future<void> startWindowDrag() => _windowChannel.startDrag();

  @override
  void dispose() {
    _disposed = true;
    _pollTimer?.cancel();
    super.dispose();
  }
}
