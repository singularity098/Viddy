# The RIFE filter: rife-ncnn-vulkan's network code (RIFE_SRC, its src folder,
# with ncnn inside) and viddy_rife.cpp, as one frei0r library. With the same
# ncnn, the Real-ESRGAN filter (../esrgan), as another.
cmake_minimum_required(VERSION 3.16)
project(viddy_rife CXX C)
set(CMAKE_CXX_STANDARD 17)
set(CMAKE_POSITION_INDEPENDENT_CODE ON)
set(CMAKE_CXX_VISIBILITY_PRESET hidden)
set(CMAKE_VISIBILITY_INLINES_HIDDEN ON)

find_package(Threads REQUIRED)
find_package(Vulkan REQUIRED)

foreach(off NCNN_INSTALL_SDK NCNN_PIXEL_ROTATE NCNN_PIXEL_AFFINE NCNN_PIXEL_DRAWING
        NCNN_BUILD_BENCHMARK NCNN_BUILD_TESTS NCNN_BUILD_TOOLS NCNN_BUILD_EXAMPLES
        NCNN_INT8 NCNN_OPENMP NCNN_SHARED_LIB)
    set(${off} OFF CACHE BOOL "" FORCE)
endforeach()
set(NCNN_SIMPLEOMP ON CACHE BOOL "" FORCE)
set(NCNN_VULKAN ON CACHE BOOL "" FORCE)
# Only the layers RIFE v4 uses (Real-ESRGAN needs no others).
file(STRINGS ${RIFE_SRC}/ncnn/src/CMakeLists.txt LAYERS REGEX "^ncnn_add_layer\\(")
set(NEEDED absval binaryop cast clip concat convolution crop deconvolution eltwise flatten
    innerproduct input interp packing padding pixelshuffle pooling prelu relu reshape sigmoid
    slice split unaryop memorydata)
foreach(l ${LAYERS})
    string(REGEX REPLACE "^ncnn_add_layer\\(([A-Za-z0-9_]+).*" "\\1" l "${l}")
    string(TOLOWER "${l}" l)
    if(NOT l IN_LIST NEEDED)
        set(WITH_LAYER_${l} OFF CACHE BOOL "" FORCE)
    endif()
endforeach()
add_subdirectory(${RIFE_SRC}/ncnn ncnn EXCLUDE_FROM_ALL)

file(GLOB COMPS ${RIFE_SRC}/*.comp)
foreach(c ${COMPS})
    get_filename_component(n ${c} NAME_WE)
    set(h ${CMAKE_CURRENT_BINARY_DIR}/${n}.comp.hex.h)
    execute_process(COMMAND ${CMAKE_COMMAND} -DSHADER_SRC=${c} -DSHADER_COMP_HEADER=${h}
        -P ${RIFE_SRC}/generate_shader_comp_header.cmake)
endforeach()

add_library(viddy_rife MODULE viddy_rife.cpp ${RIFE_SRC}/rife.cpp ${RIFE_SRC}/warp.cpp)
set_target_properties(viddy_rife PROPERTIES PREFIX "")
target_include_directories(viddy_rife PRIVATE ${RIFE_SRC} ${CMAKE_CURRENT_BINARY_DIR})
target_link_libraries(viddy_rife PRIVATE ncnn Vulkan::Vulkan Threads::Threads ${CMAKE_DL_LIBS})

add_library(viddy_esrgan MODULE ../esrgan/viddy_esrgan.cpp)
set_target_properties(viddy_esrgan PROPERTIES PREFIX "")
target_link_libraries(viddy_esrgan PRIVATE ncnn Vulkan::Vulkan Threads::Threads ${CMAKE_DL_LIBS})

# FFmpeg unloads its plugins; the Vulkan driver's threads would not survive it.
foreach(t viddy_rife viddy_esrgan)
    target_link_options(${t} PRIVATE -Wl,-z,nodelete -Wl,--exclude-libs,ALL
        -static-libstdc++ -static-libgcc)
endforeach()
