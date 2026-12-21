cmake_minimum_required(VERSION 3.14)
project(runner LANGUAGES CXX)

add_executable(${BINARY_NAME} WIN32
  "flutter_window.cpp"
  "main.cpp"
  "utils.cpp"
  "win32_window.cpp"
  "${FLUTTER_MANAGED_DIR}/generated_plugin_registrant.cc"
  "Runner.rc"
  "runner.exe.manifest"
)

apply_standard_settings(${BINARY_NAME})

target_compile_definitions(${BINARY_NAME} PRIVATE "FLUTTER_VERSION=\"${FLUTTER_VERSION}\"")
target_compile_definitions(${BINARY_NAME} PRIVATE "FLUTTER_VERSION_MAJOR=${FLUTTER_VERSION_MAJOR}")
target_compile_definitions(${BINARY_NAME} PRIVATE "FLUTTER_VERSION_MINOR=${FLUTTER_VERSION_MINOR}")
target_compile_definitions(${BINARY_NAME} PRIVATE "FLUTTER_VERSION_PATCH=${FLUTTER_VERSION_PATCH}")
target_compile_definitions(${BINARY_NAME} PRIVATE "FLUTTER_VERSION_BUILD=${FLUTTER_VERSION_BUILD}")

target_compile_definitions(${BINARY_NAME} PRIVATE "NOMINMAX")

target_link_libraries(${BINARY_NAME} PRIVATE flutter flutter_wrapper_app)
target_link_libraries(${BINARY_NAME} PRIVATE "dwmapi.lib")
target_link_options(${BINARY_NAME} PRIVATE "/MANIFESTUAC:NO")
target_include_directories(${BINARY_NAME} PRIVATE "${CMAKE_SOURCE_DIR}")

add_dependencies(${BINARY_NAME} flutter_assemble)

set(_MYGIGA_TARGET_ROOT "${CMAKE_SOURCE_DIR}/../../../target")
set(_MYGIGA_RELEASE_DLL "${_MYGIGA_TARGET_ROOT}/release/mygigadesktop.dll")
set(_MYGIGA_DEBUG_DLL "${_MYGIGA_TARGET_ROOT}/debug/mygigadesktop.dll")
if(EXISTS "${_MYGIGA_DEBUG_DLL}")
  set(_MYGIGA_DLL_SRC "$<IF:$<CONFIG:Debug>,${_MYGIGA_DEBUG_DLL},${_MYGIGA_RELEASE_DLL}>")
else()
  set(_MYGIGA_DLL_SRC "${_MYGIGA_RELEASE_DLL}")
endif()

add_custom_command(TARGET ${BINARY_NAME} POST_BUILD
  COMMAND ${CMAKE_COMMAND} -E copy_if_different
    "${_MYGIGA_DLL_SRC}"
    "$<TARGET_FILE_DIR:${BINARY_NAME}>/mygigadesktop.dll"
  COMMENT "Copying mygigadesktop.dll next to MyGiga.exe"
)
