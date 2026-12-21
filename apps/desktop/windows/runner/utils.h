#ifndef RUNNER_UTILS_H_
#define RUNNER_UTILS_H_

#include <string>
#include <vector>

void CreateAndAttachConsole();

std::string Utf8FromUtf16(const wchar_t* utf16_string);

// Returns full UTF-8 argv (including argv[0]) for C-ABI bootstrap.
std::vector<std::string> GetFullCommandLineArgumentsUtf8();

// Returns UTF-8 arguments excluding argv[0] for Dart entrypoint.
std::vector<std::string> GetCommandLineArguments();

#endif  // RUNNER_UTILS_H_
