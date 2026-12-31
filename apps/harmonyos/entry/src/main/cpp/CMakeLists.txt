cmake_minimum_required(VERSION 3.16)
project(mobileagent_napi LANGUAGES C CXX)

set(CMAKE_CXX_STANDARD 17)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
set(CMAKE_POSITION_INDEPENDENT_CODE ON)

if(NOT DEFINED AGENT_FFI_ROOT)
    get_filename_component(AGENT_FFI_ROOT "${CMAKE_CURRENT_SOURCE_DIR}/../../../../../../crates/agent-ffi" ABSOLUTE)
endif()

if(NOT DEFINED AGENT_FFI_LIB)
    set(AGENT_FFI_LIB "${CMAKE_CURRENT_SOURCE_DIR}/../../../../../../target/aarch64-unknown-linux-ohos/release/libagent_ffi.a")
endif()

add_library(agent_ffi STATIC IMPORTED)
set_target_properties(agent_ffi PROPERTIES
    IMPORTED_LOCATION "${AGENT_FFI_LIB}"
    INTERFACE_INCLUDE_DIRECTORIES "${AGENT_FFI_ROOT}/include"
)

add_library(mobileagent_napi SHARED
    napi_bridge.cpp
)

target_include_directories(mobileagent_napi PRIVATE
    "${AGENT_FFI_ROOT}/include"
)

target_compile_options(mobileagent_napi PRIVATE
    -fvisibility=hidden
    -fvisibility-inlines-hidden
    -ffunction-sections
    -fdata-sections
    -Wall
    -Wextra
)

target_link_options(mobileagent_napi PRIVATE
    "-Wl,--version-script=${CMAKE_CURRENT_SOURCE_DIR}/exports.map"
    "-Wl,--gc-sections"
    "-Wl,--exclude-libs,ALL"
)

target_link_libraries(mobileagent_napi PRIVATE
    agent_ffi
    ace_napi.z
    hilog_ndk.z
    m
    dl
    pthread
)
