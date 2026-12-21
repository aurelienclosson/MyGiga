#ifndef RUNNER_MYGIGA_BRIDGE_H_
#define RUNNER_MYGIGA_BRIDGE_H_

#include <windows.h>

#include <cstdint>
#include <cstdlib>
#include <string>
#include <vector>

// Win32 custom messages shared with `apps/desktop/src/platform/win32.rs`.
constexpr UINT kWmAppWakeShow = WM_APP + 101;
constexpr UINT kWmAppTrayQuit = WM_APP + 102;
constexpr UINT kWmAppTrayAction = WM_APP + 103;
constexpr UINT kWmAppTraySync = WM_APP + 104;

struct DesktopBootstrapOutcome {
  bool loaded = false;
  bool run_gui = false;
  int exit_code = 1;
  bool start_minimized = false;
};

class MyGigaBridge {
 public:
  using FnBootstrap = int32_t(__cdecl*)(int32_t argc, const char* const* argv,
                                        char** out_json);
  using FnInitRuntime = int32_t(__cdecl*)(intptr_t hwnd);
  using FnSyncTray = int32_t(__cdecl*)(void);
  using FnSetWindowVisible = void(__cdecl*)(uint8_t visible);
  using FnShutdown = void(__cdecl*)(void);
  using FnFreeString = void(__cdecl*)(char* ptr);

  static MyGigaBridge& Instance() {
    static MyGigaBridge instance;
    return instance;
  }

  bool EnsureLoaded() {
    if (loaded_) {
      return true;
    }

    wchar_t exe_path[MAX_PATH] = {};
    DWORD len = ::GetModuleFileNameW(nullptr, exe_path, MAX_PATH);
    if (len == 0 || len >= MAX_PATH) {
      return false;
    }

    std::wstring dir(exe_path, len);
    const size_t slash = dir.find_last_of(L"\\/");
    if (slash == std::wstring::npos) {
      return false;
    }
    const std::wstring dll_path = dir.substr(0, slash + 1) + L"mygigadesktop.dll";

    module_ = ::LoadLibraryExW(
        dll_path.c_str(), nullptr,
        LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32);
    if (!module_) {
      return false;
    }

    bootstrap_ = reinterpret_cast<FnBootstrap>(
        ::GetProcAddress(module_, "mygiga_desktop_bootstrap"));
    init_runtime_ = reinterpret_cast<FnInitRuntime>(
        ::GetProcAddress(module_, "mygiga_desktop_init_runtime"));
    sync_tray_ = reinterpret_cast<FnSyncTray>(
        ::GetProcAddress(module_, "mygiga_desktop_sync_tray_on_main_thread"));
    set_visible_ = reinterpret_cast<FnSetWindowVisible>(
        ::GetProcAddress(module_, "mygiga_desktop_set_window_visible"));
    shutdown_ = reinterpret_cast<FnShutdown>(
        ::GetProcAddress(module_, "mygiga_desktop_shutdown"));
    free_string_ = reinterpret_cast<FnFreeString>(
        ::GetProcAddress(module_, "mygiga_free_string"));

    loaded_ = (bootstrap_ != nullptr && init_runtime_ != nullptr &&
               sync_tray_ != nullptr && set_visible_ != nullptr &&
               shutdown_ != nullptr && free_string_ != nullptr);
    return loaded_;
  }

  DesktopBootstrapOutcome Bootstrap(const std::vector<std::string>& full_argv) {
    DesktopBootstrapOutcome outcome;
    if (!EnsureLoaded()) {
      return outcome;
    }
    outcome.loaded = true;

    std::vector<const char*> ptrs;
    ptrs.reserve(full_argv.size());
    for (const auto& s : full_argv) {
      ptrs.push_back(s.c_str());
    }

    char* out_json = nullptr;
    const int32_t rc = bootstrap_(
        static_cast<int32_t>(ptrs.size()),
        ptrs.empty() ? nullptr : ptrs.data(), &out_json);

    if (out_json != nullptr) {
      const std::string json(out_json);
      free_string_(out_json);
      if (rc == 0) {
        outcome.run_gui = ParseBoolField(json, "run_gui", false);
        outcome.exit_code = ParseIntField(json, "exit_code", 1);
        outcome.start_minimized = ParseBoolField(json, "start_minimized", false);
      }
    }
    return outcome;
  }

  int32_t InitRuntime(HWND hwnd) {
    if (!EnsureLoaded()) {
      return -1;
    }
    return init_runtime_(reinterpret_cast<intptr_t>(hwnd));
  }

  int32_t SyncTrayOnMainThread() {
    if (!loaded_ || !sync_tray_) {
      return 0;
    }
    return sync_tray_();
  }

  void SetWindowVisible(bool visible) {
    if (loaded_ && set_visible_) {
      set_visible_(visible ? 1 : 0);
    }
  }

  void Shutdown() {
    if (loaded_ && shutdown_) {
      shutdown_();
    }
  }

 private:
  MyGigaBridge() = default;
  ~MyGigaBridge() {
    if (module_) {
      ::FreeLibrary(module_);
      module_ = nullptr;
    }
  }

  static bool ParseBoolField(const std::string& json, const char* key,
                             bool fallback) {
    const std::string needle = std::string("\"") + key + "\":";
    const size_t pos = json.find(needle);
    if (pos == std::string::npos) {
      return fallback;
    }
    size_t val = pos + needle.size();
    while (val < json.size() && (json[val] == ' ' || json[val] == '\t')) {
      ++val;
    }
    if (json.compare(val, 4, "true") == 0) {
      return true;
    }
    if (json.compare(val, 5, "false") == 0) {
      return false;
    }
    return fallback;
  }

  static int ParseIntField(const std::string& json, const char* key,
                           int fallback) {
    const std::string needle = std::string("\"") + key + "\":";
    const size_t pos = json.find(needle);
    if (pos == std::string::npos) {
      return fallback;
    }
    size_t val = pos + needle.size();
    while (val < json.size() && (json[val] == ' ' || json[val] == '\t')) {
      ++val;
    }
    char* end = nullptr;
    const long parsed = std::strtol(json.c_str() + val, &end, 10);
    if (end == json.c_str() + val) {
      return fallback;
    }
    return static_cast<int>(parsed);
  }

  HMODULE module_ = nullptr;
  bool loaded_ = false;
  FnBootstrap bootstrap_ = nullptr;
  FnInitRuntime init_runtime_ = nullptr;
  FnSyncTray sync_tray_ = nullptr;
  FnSetWindowVisible set_visible_ = nullptr;
  FnShutdown shutdown_ = nullptr;
  FnFreeString free_string_ = nullptr;
};

#endif  // RUNNER_MYGIGA_BRIDGE_H_
