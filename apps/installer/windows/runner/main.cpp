#include <flutter/dart_project.h>
#include <flutter/flutter_view_controller.h>
#include <windows.h>

#include <algorithm>
#include <string>
#include <vector>

#include "flutter_window.h"
#include "utils.h"

// Pin rendering strictly to the Intel UHD iGPU so the RTX 5060 dGPU remains in D3cold.
extern "C" {
__declspec(dllexport) unsigned long NvOptimusEnablement = 0;
__declspec(dllexport) int AmdPowerXpressRequestHighPerformance = 0;
}

namespace {

bool HasUninstallFlag(const std::vector<std::string>& args) {
  for (const auto& arg : args) {
    if (arg == "--uninstall" || arg == "/uninstall") {
      return true;
    }
  }
  return false;
}

}  // namespace

int APIENTRY wWinMain(_In_ HINSTANCE instance, _In_opt_ HINSTANCE prev,
                      _In_ wchar_t *command_line, _In_ int show_command) {
  const volatile unsigned long keep_nv = NvOptimusEnablement;
  const volatile int keep_amd = AmdPowerXpressRequestHighPerformance;
  (void)keep_nv;
  (void)keep_amd;

  // Attach to console when present (e.g., 'flutter run') or create a
  // new console when running with a debugger.
  if (!::AttachConsole(ATTACH_PARENT_PROCESS) && ::IsDebuggerPresent()) {
    CreateAndAttachConsole();
  }

  // Enforce in-process DirectX iGPU affinity without mutating HKCU UserGpuPreferences.
  ::SetEnvironmentVariableW(L"SHIM_MCCOMPAT", L"0x800000000");

  // Initialize COM, so that it is available for use in the library and/or
  // plugins.
  ::CoInitializeEx(nullptr, COINIT_APARTMENTTHREADED);

  flutter::DartProject project(L"data");

  std::vector<std::string> command_line_arguments =
      GetCommandLineArguments();

  const std::wstring window_title =
      HasUninstallFlag(command_line_arguments) ? L"MyGiga Uninstaller"
                                               : L"MyGiga Setup";

  project.set_dart_entrypoint_arguments(std::move(command_line_arguments));

  FlutterWindow window(project);
  Win32Window::Point origin(0, 0);
  Win32Window::Size size(560, 496);
  if (!window.Create(window_title, origin, size)) {
    return EXIT_FAILURE;
  }
  window.SetQuitOnClose(true);

  ::MSG msg;
  while (::GetMessage(&msg, nullptr, 0, 0)) {
    ::TranslateMessage(&msg);
    ::DispatchMessage(&msg);
  }

  ::CoUninitialize();
  return EXIT_SUCCESS;
}
