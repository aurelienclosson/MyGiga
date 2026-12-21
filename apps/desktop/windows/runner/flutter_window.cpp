#include "flutter_window.h"

#include <flutter/standard_method_codec.h>

#include <optional>

#include "flutter/generated_plugin_registrant.h"
#include "mygiga_bridge.h"

FlutterWindow::FlutterWindow(const flutter::DartProject& project,
                             bool start_minimized)
    : project_(project), start_minimized_(start_minimized) {}

FlutterWindow::~FlutterWindow() {}

void FlutterWindow::ShowAndFocus() {
  HWND hwnd = GetHandle();
  if (!hwnd) {
    return;
  }
  ::ShowWindow(hwnd, SW_SHOW);
  ::ShowWindow(hwnd, SW_RESTORE);
  ::SetForegroundWindow(hwnd);
  MyGigaBridge::Instance().SetWindowVisible(true);
}

void FlutterWindow::HideToTray() {
  HWND hwnd = GetHandle();
  if (!hwnd) {
    return;
  }
  ::ShowWindow(hwnd, SW_HIDE);
  MyGigaBridge::Instance().SetWindowVisible(false);
}

void FlutterWindow::RequestQuit() {
  allow_quit_ = true;
  SetQuitOnClose(true);
  HWND hwnd = GetHandle();
  if (hwnd) {
    ::DestroyWindow(hwnd);
  } else {
    ::PostQuitMessage(0);
  }
}

void FlutterWindow::RegisterWindowMethodChannel() {
  window_channel_ =
      std::make_unique<flutter::MethodChannel<flutter::EncodableValue>>(
          flutter_controller_->engine()->messenger(), "mygiga/window",
          &flutter::StandardMethodCodec::GetInstance());

  window_channel_->SetMethodCallHandler(
      [this](const flutter::MethodCall<flutter::EncodableValue>& call,
             std::unique_ptr<flutter::MethodResult<flutter::EncodableValue>>
                 result) {
        const std::string& method = call.method_name();
        if (method == "show") {
          ShowAndFocus();
          result->Success();
        } else if (method == "hideToTray") {
          HideToTray();
          result->Success();
        } else if (method == "quit") {
          result->Success();
          RequestQuit();
        } else if (method == "startDrag") {
          HWND hwnd = GetHandle();
          if (hwnd) {
            ::ReleaseCapture();
            ::SendMessage(hwnd, WM_NCLBUTTONDOWN, HTCAPTION, 0);
          }
          result->Success();
        } else if (method == "getWindowState") {
          HWND hwnd = GetHandle();
          const bool visible =
              hwnd != nullptr && ::IsWindowVisible(hwnd) && !::IsIconic(hwnd);
          const bool focused =
              hwnd != nullptr && ::GetForegroundWindow() == hwnd;
          flutter::EncodableMap state;
          state[flutter::EncodableValue("visible")] =
              flutter::EncodableValue(visible);
          state[flutter::EncodableValue("focused")] =
              flutter::EncodableValue(focused);
          result->Success(flutter::EncodableValue(state));
        } else {
          result->NotImplemented();
        }
      });
}

bool FlutterWindow::OnCreate() {
  if (!Win32Window::OnCreate()) {
    return false;
  }

  RECT frame = GetClientArea();

  flutter_controller_ = std::make_unique<flutter::FlutterViewController>(
      frame.right - frame.left, frame.bottom - frame.top, project_);
  if (!flutter_controller_->engine() || !flutter_controller_->view()) {
    return false;
  }

  RegisterPlugins(flutter_controller_->engine());
  SetChildContent(flutter_controller_->view()->GetNativeWindow());
  RegisterWindowMethodChannel();

  // Initialize Rust runtime & TrayController strictly on the Win32 main UI/message-pump thread.
  MyGigaBridge::Instance().InitRuntime(GetHandle());

  if (start_minimized_) {
    HideToTray();
  } else {
    flutter_controller_->engine()->SetNextFrameCallback([this]() {
      this->Show();
      MyGigaBridge::Instance().SetWindowVisible(true);
    });
    flutter_controller_->ForceRedraw();
  }

  return true;
}

void FlutterWindow::OnDestroy() {
  if (!shutdown_called_) {
    shutdown_called_ = true;
    MyGigaBridge::Instance().Shutdown();
  }
  window_channel_.reset();
  if (flutter_controller_) {
    flutter_controller_ = nullptr;
  }

  Win32Window::OnDestroy();
}

LRESULT
FlutterWindow::MessageHandler(HWND hwnd, UINT const message,
                              WPARAM const wparam,
                              LPARAM const lparam) noexcept {
  if (flutter_controller_) {
    std::optional<LRESULT> result =
        flutter_controller_->HandleTopLevelWindowProc(hwnd, message, wparam,
                                                      lparam);
    if (result) {
      return *result;
    }
  }

  switch (message) {
    case WM_FONTCHANGE:
      if (flutter_controller_ && flutter_controller_->engine()) {
        flutter_controller_->engine()->ReloadSystemFonts();
      }
      break;

    case kWmAppWakeShow:
      ShowAndFocus();
      return 0;

    case kWmAppTrayQuit:
      RequestQuit();
      return 0;

    case kWmAppTrayAction:
    case kWmAppTraySync:
      if (MyGigaBridge::Instance().SyncTrayOnMainThread() == 1) {
        RequestQuit();
      }
      return 0;

    case WM_CLOSE:
      if (!allow_quit_) {
        HideToTray();
        return 0;
      }
      break;

    case WM_SIZE:
      if (wparam == SIZE_MINIMIZED) {
        MyGigaBridge::Instance().SetWindowVisible(false);
      } else {
        const bool vis = ::IsWindowVisible(hwnd) && !::IsIconic(hwnd);
        MyGigaBridge::Instance().SetWindowVisible(vis);
      }
      break;

    case WM_ACTIVATE: {
      const bool vis = ::IsWindowVisible(hwnd) && !::IsIconic(hwnd);
      MyGigaBridge::Instance().SetWindowVisible(vis);
      break;
    }

    case WM_GETMINMAXINFO: {
      auto* mmi = reinterpret_cast<MINMAXINFO*>(lparam);
      HMONITOR monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
      UINT dpi = FlutterDesktopGetDpiForMonitor(monitor);
      if (dpi < 96) {
        dpi = 96;
      }
      const double scale = static_cast<double>(dpi) / 96.0;
      mmi->ptMinTrackSize.x = static_cast<LONG>(820.0 * scale);
      mmi->ptMinTrackSize.y = static_cast<LONG>(600.0 * scale);
      return 0;
    }
  }

  return Win32Window::MessageHandler(hwnd, message, wparam, lparam);
}
