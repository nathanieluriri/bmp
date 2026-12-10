# Project-level configuration.
cmake_minimum_required(VERSION 3.14)
project(bmp_desktop LANGUAGES CXX)

# The name of the executable created for the application. Change this to change
# the on-disk name of your application.
set(BINARY_NAME "bmp_desktop")

# Explicitly opt in to modern CMake behaviors to avoid warnings with recent
# versions of CMake.
cmake_policy(VERSION 3.14...3.25)

# Define build configuration option.
get_property(IS_MULTICONFIG GLOBAL PROPERTY GENERATOR_IS_MULTI_CONFIG)
if(IS_MULTICONFIG)
  set(CMAKE_CONFIGURATION_TYPES "Debug;Profile;Release"
    CACHE STRING "" FORCE)
else()
  if(NOT CMAKE_BUILD_TYPE AND NOT CMAKE_CONFIGURATION_TYPES)
    set(CMAKE_BUILD_TYPE "Debug" CACHE
      STRING "Flutter build mode" FORCE)
    set_property(CACHE CMAKE_BUILD_TYPE PROPERTY STRINGS
      "Debug" "Profile" "Release")
  endif()
endif()
# Define settings for the Profile build mode.
set(CMAKE_EXE_LINKER_FLAGS_PROFILE "${CMAKE_EXE_LINKER_FLAGS_RELEASE}")
set(CMAKE_SHARED_LINKER_FLAGS_PROFILE "${CMAKE_SHARED_LINKER_FLAGS_RELEASE}")
set(CMAKE_C_FLAGS_PROFILE "${CMAKE_C_FLAGS_RELEASE}")
set(CMAKE_CXX_FLAGS_PROFILE "${CMAKE_CXX_FLAGS_RELEASE}")

# Use Unicode for all projects.
add_definitions(-DUNICODE -D_UNICODE)

# Compilation settings that should be applied to most targets.
#
# Be cautious about adding new options here, as plugins use this function by
# default. In most cases, you should add new options to specific targets instead
# of modifying this function.
function(APPLY_STANDARD_SETTINGS TARGET)
  target_compile_features(${TARGET} PUBLIC cxx_std_17)
  target_compile_options(${TARGET} PRIVATE /W4 /WX /wd4100)
  target_compile_options(${TARGET} PRIVATE /EHsc)
  target_compile_definitions(${TARGET} PRIVATE "_HAS_EXCEPTIONS=0")
  target_compile_definitions(${TARGET} PRIVATE "$<$<CONFIG:Debug>:_DEBUG>")
endfunction()

# Flutter library and tool build rules.
set(FLUTTER_MANAGED_DIR "${CMAKE_CURRENT_SOURCE_DIR}/flutter")
add_subdirectory(${FLUTTER_MANAGED_DIR})

# Application build; see runner/CMakeLists.txt.
add_subdirectory("runner")


# Generated plugin build rules, which manage building the plugins and adding
# them to the application.
include(flutter/generated_plugins.cmake)


# === Rust engine ===
#
# `bmp_bridge` is the cdylib the Dart side opens at startup (see
# packages/bmp_bridge/lib/src/backend.dart). Building it here means
# `flutter run -d windows` and `flutter build windows` always ship the bridge that
# matches the Dart sources in the same checkout — there is no separate "publish the
# DLL" step to forget, and no version skew to debug. cargo builds for its own host
# triple, which is what a Windows machine is; to cross-compile, pass the triple here.
find_program(BMP_CARGO_EXECUTABLE cargo REQUIRED)

# Normalised so the generated build system shows a real path, and so the checkout
# can be renamed or moved without editing this file.
get_filename_component(BMP_REPO_ROOT "${CMAKE_CURRENT_SOURCE_DIR}/../../.." ABSOLUTE)
set(BMP_RUST_MANIFEST "${BMP_REPO_ROOT}/rust/bmp-bridge/Cargo.toml")
# The workspace target dir, so the CLI, the tests and this build share objects.
set(BMP_RUST_TARGET_DIR "${BMP_REPO_ROOT}/target")

if(CMAKE_BUILD_TYPE STREQUAL "Debug")
  set(BMP_CARGO_ARGS "")
  set(BMP_CARGO_PROFILE_DIR "debug")
else()
  # Both Profile and Release want optimised audio code; a debug bridge drops
  # frames at 48 kHz.
  set(BMP_CARGO_ARGS "--release")
  set(BMP_CARGO_PROFILE_DIR "release")
endif()

set(BMP_BRIDGE_DLL "${BMP_RUST_TARGET_DIR}/${BMP_CARGO_PROFILE_DIR}/bmp_bridge.dll")

add_custom_target(bmp_bridge ALL
  COMMAND "${BMP_CARGO_EXECUTABLE}" build
    --manifest-path "${BMP_RUST_MANIFEST}"
    --target-dir "${BMP_RUST_TARGET_DIR}"
    ${BMP_CARGO_ARGS}
  BYPRODUCTS "${BMP_BRIDGE_DLL}"
  WORKING_DIRECTORY "${CMAKE_CURRENT_SOURCE_DIR}/../../.."
  COMMENT "Building the BMP Rust bridge (${BMP_CARGO_PROFILE_DIR})"
  VERBATIM
)

# The runner opens the library next to the executable, so it has to be copied
# there, and it has to exist before the runner links.
add_dependencies(${BINARY_NAME} bmp_bridge)

# add_custom_command(TARGET ...) is only legal in the directory that creates the
# target, and ${BINARY_NAME} is created in runner/CMakeLists.txt. Using it here
# fails configuration with "TARGET 'bmp_desktop' was not created in this
# directory", so the copy is a target of its own that depends on the executable.
add_custom_target(bmp_bridge_bundle ALL
  COMMAND "${CMAKE_COMMAND}" -E copy_if_different
    "${BMP_BRIDGE_DLL}" "$<TARGET_FILE_DIR:${BINARY_NAME}>/bmp_bridge.dll"
  COMMENT "Copying bmp_bridge.dll next to ${BINARY_NAME}.exe"
  VERBATIM
)
add_dependencies(bmp_bridge_bundle ${BINARY_NAME})

# === Installation ===
# Support files are copied into place next to the executable, so that it can
# run in place. This is done instead of making a separate bundle (as on Linux)
# so that building and running from within Visual Studio will work.
set(BUILD_BUNDLE_DIR "$<TARGET_FILE_DIR:${BINARY_NAME}>")
# Make the "install" step default, as it's required to run.
set(CMAKE_VS_INCLUDE_INSTALL_TO_DEFAULT_BUILD 1)
if(CMAKE_INSTALL_PREFIX_INITIALIZED_TO_DEFAULT)
  set(CMAKE_INSTALL_PREFIX "${BUILD_BUNDLE_DIR}" CACHE PATH "..." FORCE)
endif()

set(INSTALL_BUNDLE_DATA_DIR "${CMAKE_INSTALL_PREFIX}/data")
set(INSTALL_BUNDLE_LIB_DIR "${CMAKE_INSTALL_PREFIX}")

install(TARGETS ${BINARY_NAME} RUNTIME DESTINATION "${CMAKE_INSTALL_PREFIX}"
  COMPONENT Runtime)

install(FILES "${FLUTTER_ICU_DATA_FILE}" DESTINATION "${INSTALL_BUNDLE_DATA_DIR}"
  COMPONENT Runtime)

install(FILES "${FLUTTER_LIBRARY}" DESTINATION "${INSTALL_BUNDLE_LIB_DIR}"
  COMPONENT Runtime)

if(PLUGIN_BUNDLED_LIBRARIES)
  install(FILES "${PLUGIN_BUNDLED_LIBRARIES}"
    DESTINATION "${INSTALL_BUNDLE_LIB_DIR}"
    COMPONENT Runtime)
endif()

# The Rust bridge, installed next to the executable as the one library the Dart
# side is told to open (see initBmpBridge in packages/bmp_bridge).
install(FILES "${BMP_BRIDGE_DLL}" DESTINATION "${INSTALL_BUNDLE_LIB_DIR}"
  COMPONENT Runtime)

# Copy the native assets provided by the hook/build.dart from all packages.
set(NATIVE_ASSETS_DIR "${PROJECT_BUILD_DIR}native_assets/windows/")
install(DIRECTORY "${NATIVE_ASSETS_DIR}"
   DESTINATION "${INSTALL_BUNDLE_LIB_DIR}"
   COMPONENT Runtime)

# Fully re-copy the assets directory on each build to avoid having stale files
# from a previous install.
set(FLUTTER_ASSET_DIR_NAME "flutter_assets")
install(CODE "
  file(REMOVE_RECURSE \"${INSTALL_BUNDLE_DATA_DIR}/${FLUTTER_ASSET_DIR_NAME}\")
  " COMPONENT Runtime)
install(DIRECTORY "${PROJECT_BUILD_DIR}/${FLUTTER_ASSET_DIR_NAME}"
  DESTINATION "${INSTALL_BUNDLE_DATA_DIR}" COMPONENT Runtime)

# Install the AOT library on non-Debug builds only.
install(FILES "${AOT_LIBRARY}" DESTINATION "${INSTALL_BUNDLE_DATA_DIR}"
  CONFIGURATIONS Profile;Release
  COMPONENT Runtime)
