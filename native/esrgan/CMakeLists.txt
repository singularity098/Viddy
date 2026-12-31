# The Real-ESRGAN filter, as a frei0r library with ncnn (NCNN_SRC, its source)
# inside. A newer ncnn than RIFE's: it uses the matrix units of today's graphics
# cards (VK_KHR_cooperative_matrix).
cmake_minimum_required(VERSION 3.16)
project(viddy_esrgan CXX C)
set(CMAKE_CXX_STANDARD 17)
set(CMAKE_POSITION_INDEPENDENT_CODE ON)
set(CMAKE_CXX_VISIBILITY_PRESET hidden)
set(CMAKE_VISIBILITY_INLINES_HIDDEN ON)

find_package(Threads REQUIRED)

foreach(off NCNN_INSTALL_SDK NCNN_PIXEL NCNN_PIXEL_ROTATE NCNN_PIXEL_AFFINE NCNN_PIXEL_DRAWING
        NCNN_BUILD_BENCHMARK NCNN_BUILD_TESTS NCNN_BUILD_TOOLS NCNN_BUILD_EXAMPLES
        NCNN_INT8 NCNN_BF16 NCNN_OPENMP NCNN_SHARED_LIB NCNN_RUNTIME_CPU)
    set(${off} OFF CACHE BOOL "" FORCE)
endforeach()
# Without NCNN_RUNTIME_CPU ncnn is built throughout for the best processor it
# knows, and is an illegal instruction on any other (AVX-512, on most). The GPU
# does the work here, so what every x86-64 has will do.
foreach(off NCNN_AVX NCNN_FMA NCNN_FMA4 NCNN_AVX512)
    set(${off} OFF CACHE BOOL "" FORCE)
endforeach()
set(NCNN_SIMPLEOMP ON CACHE BOOL "" FORCE)
set(NCNN_VULKAN ON CACHE BOOL "" FORCE)
# (With its own Vulkan headers, and the system's loader looked for as it runs.)
set(NCNN_SIMPLEVK ON CACHE BOOL "" FORCE)
# Only the layers the networks use, and those ncnn needs for them.
file(STRINGS ${NCNN_SRC}/src/CMakeLists.txt LAYERS REGEX "^ncnn_add_layer\\(")
set(NEEDED cast clip convolution flatten innerproduct input packing padding pixelshuffle prelu
    relu reshape sigmoid)
foreach(l ${LAYERS})
    string(REGEX REPLACE "^ncnn_add_layer\\(([A-Za-z0-9_]+).*" "\\1" l "${l}")
    string(TOLOWER "${l}" l)
    if(NOT l IN_LIST NEEDED)
        set(WITH_LAYER_${l} OFF CACHE BOOL "" FORCE)
    endif()
endforeach()
add_subdirectory(${NCNN_SRC} ncnn EXCLUDE_FROM_ALL)

add_library(viddy_esrgan MODULE viddy_esrgan.cpp)
set_target_properties(viddy_esrgan PROPERTIES PREFIX "")
target_link_libraries(viddy_esrgan PRIVATE ncnn Threads::Threads ${CMAKE_DL_LIBS})
# FFmpeg unloads its plugins; the Vulkan driver's threads would not survive it.
target_link_options(viddy_esrgan PRIVATE -Wl,-z,nodelete -Wl,--exclude-libs,ALL
    -static-libstdc++ -static-libgcc)
