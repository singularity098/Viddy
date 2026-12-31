# The motion filter: MVTools (MVTOOLS_SRC, its src folder) as it is, with
# VapourSynth's headers (VAPOURSYNTH_INCLUDE) and host.cpp in place of
# VapourSynth, and viddy_motion.cpp, as one frei0r library. For Linux and
# Android.
cmake_minimum_required(VERSION 3.16)
project(viddy_motion CXX)
set(CMAKE_CXX_STANDARD 17)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
set(CMAKE_POSITION_INDEPENDENT_CODE ON)
set(CMAKE_CXX_VISIBILITY_PRESET hidden)
set(CMAKE_VISIBILITY_INLINES_HIDDEN ON)
find_package(Threads REQUIRED)

# The program for the graphics chip. (The NDK has glslc; distributions have one or the other.)
find_program(GLSLC glslc PATHS "$ENV{ANDROID_NDK_HOME}/shader-tools/linux-x86_64"
    NO_CMAKE_FIND_ROOT_PATH)
find_program(GLSLANG glslangValidator NO_CMAKE_FIND_ROOT_PATH)
set(DRAW ${CMAKE_CURRENT_SOURCE_DIR}/draw.comp)
set(DRAW_INC ${CMAKE_CURRENT_BINARY_DIR}/draw.inc)
if(GLSLC)
    set(TO_SPIRV ${GLSLC} -O -mfmt=num -o ${DRAW_INC} ${DRAW})
elseif(GLSLANG)
    set(TO_SPIRV ${GLSLANG} -V -x -o ${DRAW_INC} ${DRAW})
else()
    message(FATAL_ERROR "glslc or glslangValidator is needed")
endif()
add_custom_command(OUTPUT ${DRAW_INC} COMMAND ${TO_SPIRV} DEPENDS ${DRAW} VERBATIM)

# (Of MVTools, what finding the motion takes.)
set(MVTOOLS CopyCode CPU DCTFFTW Fakery GroupOfPlanes Luma MaskFun MVAnalyse MVAnalysisData
    MVFrame MVSuper PlaneOfBlocks SADFunctions)
set(AVX2 MVFrame_AVX2 SADFunctions_AVX2)
list(TRANSFORM MVTOOLS REPLACE "(.+)" "${MVTOOLS_SRC}/\\1.cpp")
list(TRANSFORM AVX2 REPLACE "(.+)" "${MVTOOLS_SRC}/\\1.cpp")

add_library(viddy_motion MODULE viddy_motion.cpp host.cpp mover.cpp gpu.cpp ${DRAW_INC}
    ${MVTOOLS})
target_include_directories(viddy_motion PRIVATE ${CMAKE_CURRENT_SOURCE_DIR} ${CMAKE_CURRENT_BINARY_DIR}
    ${MVTOOLS_SRC} ${VAPOURSYNTH_INCLUDE})
target_compile_definitions(viddy_motion PRIVATE PACKAGE_VERSION="29")
set_source_files_properties(${MVTOOLS} ${AVX2} PROPERTIES COMPILE_OPTIONS -w)

if(CMAKE_SYSTEM_PROCESSOR MATCHES "x86_64|AMD64")
    if(ANDROID)
        # (The NDK's is yasm, which is too old for this.)
        find_program(NASM nasm REQUIRED NO_CMAKE_FIND_ROOT_PATH)
        set(CMAKE_ASM_NASM_COMPILER ${NASM})
    endif()
    enable_language(ASM_NASM)
    target_compile_definitions(viddy_motion PRIVATE $<$<COMPILE_LANGUAGE:CXX>:MVTOOLS_X86>)
    # (Used where the processor has AVX2: MVTools looks.)
    target_sources(viddy_motion PRIVATE ${AVX2})
    set_source_files_properties(${AVX2} PROPERTIES COMPILE_OPTIONS "-w;-march=x86-64-v3")
    add_library(asm OBJECT ${MVTOOLS_SRC}/asm/const-a.asm ${MVTOOLS_SRC}/asm/cpu-a.asm
        ${MVTOOLS_SRC}/asm/pixel-a.asm ${MVTOOLS_SRC}/asm/sad-a.asm)
    target_include_directories(asm PRIVATE ${MVTOOLS_SRC}/asm/include)
    target_compile_definitions(asm PRIVATE ARCH_X86_64=1 BIT_DEPTH=8 HIGH_BIT_DEPTH=0 PIC
        private_prefix=mvtools)
    target_sources(viddy_motion PRIVATE $<TARGET_OBJECTS:asm>)
elseif(CMAKE_SYSTEM_PROCESSOR MATCHES "aarch64|arm64")
    target_compile_definitions(viddy_motion PRIVATE MVTOOLS_ARM)
endif()

# Its threads would not survive being unloaded while they end. (Android only
# unpacks libraries named lib*.so, so it is named so everywhere.)
target_link_libraries(viddy_motion PRIVATE Threads::Threads ${CMAKE_DL_LIBS})
target_link_options(viddy_motion PRIVATE -Wl,-z,defs -Wl,-z,nodelete -Wl,--exclude-libs,ALL
    -Wl,-Bsymbolic -static-libstdc++)
if(ANDROID)
    # (Newer phones have larger pages.)
    target_link_options(viddy_motion PRIVATE -Wl,-z,max-page-size=16384)
else()
    target_link_options(viddy_motion PRIVATE -static-libgcc)
endif()
