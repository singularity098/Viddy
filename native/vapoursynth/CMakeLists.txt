# The filter that runs VapourSynth scripts, as a frei0r library. It needs nothing
# of VapourSynth itself: that is Python's, where the script runs. Linux only.
cmake_minimum_required(VERSION 3.16)
project(viddy_vapoursynth CXX)
set(CMAKE_CXX_STANDARD 17)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
set(CMAKE_POSITION_INDEPENDENT_CODE ON)
set(CMAKE_CXX_VISIBILITY_PRESET hidden)
find_package(Threads REQUIRED)

# host.py, as numbers.
set(HOST ${CMAKE_CURRENT_SOURCE_DIR}/host.py)
set_property(DIRECTORY APPEND PROPERTY CMAKE_CONFIGURE_DEPENDS ${HOST})
file(READ ${HOST} CODE HEX)
string(REGEX REPLACE "([0-9a-f][0-9a-f])" "0x\\1," CODE "${CODE}")
file(WRITE ${CMAKE_CURRENT_BINARY_DIR}/host.inc "${CODE}\n")

add_library(viddy_vapoursynth MODULE viddy_vapoursynth.cpp sandbox.cpp)
set_target_properties(viddy_vapoursynth PROPERTIES PREFIX "")
target_include_directories(viddy_vapoursynth PRIVATE ${CMAKE_CURRENT_BINARY_DIR})
target_compile_options(viddy_vapoursynth PRIVATE -Wall -Wextra)
# FFmpeg unloads its plugins; the thread that keeps the scripts would not survive it.
target_link_libraries(viddy_vapoursynth PRIVATE Threads::Threads)
target_link_options(viddy_vapoursynth PRIVATE -Wl,-z,defs -Wl,-z,nodelete -Wl,--exclude-libs,ALL
    -static-libstdc++ -static-libgcc)
