cmake_minimum_required(VERSION 3.21)
project(photo_codecs LANGUAGES C CXX)

include(ExternalProject)

set(CODEC_PREFIX "${CMAKE_BINARY_DIR}/codec-prefix")
set(COMMON_ARGS
    -DCMAKE_BUILD_TYPE=Release
    -DCMAKE_INSTALL_PREFIX=${CODEC_PREFIX}
    -DCMAKE_INSTALL_LIBDIR=lib
    -DBUILD_SHARED_LIBS=OFF)

ExternalProject_Add(libjpeg_turbo_external
    GIT_REPOSITORY https://github.com/libjpeg-turbo/libjpeg-turbo.git
    GIT_TAG 3.1.4.1
    GIT_SHALLOW TRUE
    CMAKE_ARGS
        ${COMMON_ARGS}
        -DENABLE_SHARED=OFF
        -DENABLE_STATIC=ON
        -DWITH_JAVA=OFF
        -DWITH_TOOLS=OFF
        -DWITH_TESTS=OFF)

ExternalProject_Add(libde265_external
    GIT_REPOSITORY https://github.com/strukturag/libde265.git
    GIT_TAG v1.1.3
    GIT_SHALLOW TRUE
    CMAKE_ARGS
        ${COMMON_ARGS}
        -DENABLE_DEC265=OFF
        -DENABLE_SDL=OFF)

ExternalProject_Add(libheif_external
    DEPENDS libde265_external
    GIT_REPOSITORY https://github.com/strukturag/libheif.git
    GIT_TAG v1.23.7
    GIT_SHALLOW TRUE
    CMAKE_ARGS
        ${COMMON_ARGS}
        -DCMAKE_PREFIX_PATH=${CODEC_PREFIX}
        "-DCMAKE_CXX_FLAGS=${CMAKE_CXX_FLAGS} -DLIBDE265_STATIC_BUILD"
        -DBUILD_TESTING=OFF
        -DENABLE_PLUGIN_LOADING=OFF
        -DWITH_EXAMPLES=OFF
        -DWITH_LIBDE265=ON
        -DWITH_LIBDE265_PLUGIN=OFF
        -DWITH_X265=OFF
        -DWITH_X264=OFF
        -DWITH_OpenH264_DECODER=OFF
        -DWITH_AOM_DECODER=OFF
        -DWITH_AOM_ENCODER=OFF
        -DWITH_DAV1D=OFF
        -DWITH_LIBSHARPYUV=OFF
        -DWITH_UNCOMPRESSED_CODEC=OFF)

add_library(photo_codecs STATIC photo_codecs.cpp)
add_dependencies(photo_codecs
    libjpeg_turbo_external
    libde265_external
    libheif_external)
target_compile_features(photo_codecs PRIVATE cxx_std_17)
target_compile_definitions(photo_codecs PRIVATE LIBHEIF_STATIC_BUILD)
target_include_directories(photo_codecs PRIVATE "${CODEC_PREFIX}/include")

install(TARGETS photo_codecs ARCHIVE DESTINATION lib)
install(DIRECTORY "${CODEC_PREFIX}/lib/" DESTINATION lib)
