cmake_minimum_required(VERSION 3.22.1)

project("shizuku")

set(CMAKE_CXX_STANDARD 17)

add_compile_options(-Werror=format -fdata-sections -ffunction-sections -fno-exceptions -fno-rtti -fno-threadsafe-statics)

if (NOT CMAKE_BUILD_TYPE STREQUAL "Debug")
    message("Builing Release...")

    add_compile_options(-Os -flto -fvisibility=hidden -fvisibility-inlines-hidden)
    add_link_options(-flto -Wl,--exclude-libs,ALL -Wl,--gc-sections -Wl,--strip-all)
else ()
    message("Builing Debug...")

    add_definitions(-DDEBUG)
endif ()

find_package(boringssl REQUIRED CONFIG)
find_package(cxx REQUIRED CONFIG)

if (ANDROID_ABI STREQUAL "arm64-v8a")
    set(RUST_TARGET "aarch64-linux-android")
elseif (ANDROID_ABI STREQUAL "armeabi-v7a")
    set(RUST_TARGET "armv7-linux-androideabi")
elseif (ANDROID_ABI STREQUAL "x86")
    set(RUST_TARGET "i686-linux-android")
elseif (ANDROID_ABI STREQUAL "x86_64")
    set(RUST_TARGET "x86_64-linux-android")
else ()
    message(FATAL_ERROR "Unsupported Android ABI for Rust: ${ANDROID_ABI}")
endif ()

set(RUST_NATIVE_LIB "${CMAKE_CURRENT_LIST_DIR}/../../../../rust/native/target/${RUST_TARGET}/release/libshizuku_native.a")
if (NOT EXISTS "${RUST_NATIVE_LIB}")
    message(FATAL_ERROR "Rust native library not found: ${RUST_NATIVE_LIB}. Install Rust and cargo-ndk, then run the Gradle build.")
endif ()

add_library(shizuku_rust STATIC IMPORTED GLOBAL)
set_target_properties(shizuku_rust PROPERTIES IMPORTED_LOCATION "${RUST_NATIVE_LIB}")

add_executable(libshizuku.so
        starter.cpp android.cpp misc_ffi.cpp selinux.cpp cgroup_ffi.cpp)

target_link_libraries(libshizuku.so log cxx::cxx shizuku_rust dl)

if (NOT CMAKE_BUILD_TYPE STREQUAL "Debug")
    add_custom_command(TARGET libshizuku.so POST_BUILD
            COMMAND ${CMAKE_STRIP} --remove-section=.comment "${CMAKE_LIBRARY_OUTPUT_DIRECTORY}/libshizuku.so")
endif ()

add_library(adb SHARED
        adb_pairing.cpp)

target_link_libraries(adb log boringssl::crypto_static cxx::cxx)

if (NOT CMAKE_BUILD_TYPE STREQUAL "Debug")
    add_custom_command(TARGET adb POST_BUILD
            COMMAND ${CMAKE_STRIP} --remove-section=.comment "${CMAKE_LIBRARY_OUTPUT_DIRECTORY}/libadb.so")
endif ()
