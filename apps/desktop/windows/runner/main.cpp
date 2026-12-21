#include <flutter/dart_project.h>
#include <flutter/flutter_view_controller.h>
#include <windows.h>

#include <algorithm>
#include <vector>

#include "flutter_window.h"
#include "mygiga_bridge.h"
#include "utils.h"

// Pin UI rendering to the Intel UHD iGPU so RTX 5060 remains in D3cold sleep.
extern "C" {
__declspec(dllexport) unsigned long NvOptimusEnablement = 0;
__declspec(dllexport) int AmdPowerXpressRequestHighPerformance = 0;
}

namespace {

void ComputeCenteredWindowBounds(unsigned int desired_w, unsigned int desired_h,
                                 Win32Window::Point& out_origin,
                                 Win32Window::Size& out_size) {
  RECT work_rect{};
  const BOOL ok =
      ::SystemParametersInfoW(SPI_GETWORKAREA, 0, &work_rect, 0);

  const POINT probe_pt = {0, 0};
  HMONITOR monitor = ::MonitorFromPoint(probe_pt, MONITOR_DEFAULTTOPRIMARY);
  UINT dpi = FlutterDesktopGetDpiForMonitor(monitor);
  if (dpi < 96) {
    dpi = 96;
  }
  const double scale = static_cast<double>(dpi) / 96.0;

  if (ok && work_rect.right > work_rect.left &&
      work_rect.bottom > work_rect.top) {
    const double left_dip = static_cast<double>(work_rect.left) / scale;
    const double top_dip = static_cast<double>(work_rect.top) / scale;
    const double work_w =
        static_cast<double>(work_rect.right - work_rect.left) / scale;
    const double work_h =
        static_cast<double>(work_rect.bottom - work_rect.top) / scale;

    const double avail_w = std::max(680.0, work_w - 24.0);
    const double avail_h = std::max(500.0, work_h - 24.0);
    const double final_w = std::min(static_cast<double>(desired_w), avail_w);
    const double final_h = std::min(static_cast<double>(desired_h), avail_h);

    const double x = std::max(left_dip + 8.0, left_dip + (work_w - final_w) * 0.5);
    const double y = std::max(top_dip + 8.0, top_dip + (work_h - final_h) * 0.5);

    out_origin = Win32Window::Point(static_cast<unsigned int>(x),
                                    static_cast<unsigned int>(y));
    out_size = Win32Window::Size(static_cast<unsigned int>(final_w),
                                 static_cast<unsigned int>(final_h));
  } else {
    out_origin = Win32Window::Point(280, 160);
    out_size = Win32Window::Size(desired_w, desired_h);
  }
}

}  // namespace

int APIENTRY wWinMain(_In_ HINSTANCE instance, _In_opt_ HINSTANCE prev,
                      _In_ wchar_t* command_line, _In_ int show_command) {
  if (::IsDebuggerPresent()) {
    CreateAndAttachConsole();
  }

  const std::vector<std::string> full_argv = GetFullCommandLineArgumentsUtf8();
  const DesktopBootstrapOutcome bootstrap =
      MyGigaBridge::Instance().Bootstrap(full_argv);

  if (!bootstrap.loaded) {
    ::MessageBoxW(nullptr, L"Failed to load mygigadesktop.dll from app directory.",
                  L"MyGiga", MB_OK | MB_ICONERROR);
    return EXIT_FAILURE;
  }

  // Headless CLI (--self-test, --unpin-gimate, --help, --version), UAC relaunch,
  // shadow delegation, or secondary single-instance exit cleanly with zero GUI startup.
  if (!bootstrap.run_gui) {
    return bootstrap.exit_code;
  }

  ::CoInitializeEx(nullptr, COINIT_APARTMENTTHREADED);

  flutter::DartProject project(L"data");
  project.set_dart_entrypoint_arguments(GetCommandLineArguments());

  FlutterWindow window(project, bootstrap.start_minimized);
  Win32Window::Point origin(280, 160);
  Win32Window::Size size(920, 650);
  ComputeCenteredWindowBounds(920, 650, origin, size);

  if (!window.Create(L"MyGiga", origin, size)) {
    ::CoUninitialize();
    return EXIT_FAILURE;
  }
  window.SetQuitOnClose(true);

  ::MSG msg{};
  while (::GetMessage(&msg, nullptr, 0, 0)) {
    ::TranslateMessage(&msg);
    ::DispatchMessage(&msg);
  }

  ::CoUninitialize();
  return EXIT_SUCCESS;
}
