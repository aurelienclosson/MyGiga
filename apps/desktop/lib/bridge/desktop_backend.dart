import '../models/desktop_action.dart';
import '../models/desktop_snapshot.dart';

/// Abstract backend interface decoupling the Flutter UI from `mygigadesktop.dll` FFI
/// so `flutter test` can run deterministically against an in-memory mock.
abstract class DesktopBackend {
  DesktopSnapshot getSnapshot();

  DesktopSnapshot tick({
    required bool windowVisible,
    required bool windowFocused,
  });

  DesktopSnapshot dispatch(DesktopAction action);

  void setWindowVisible(bool visible);

  void shutdown();
}
