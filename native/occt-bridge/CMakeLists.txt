cmake_minimum_required(VERSION 3.24)
project(InduForgeBridge LANGUAGES CXX)
file(GLOB_RECURSE HEADER "${SDK}/Standard_Version.hxx")
file(GLOB_RECURSE KERNEL "${SDK}/TKernel.lib")
list(GET HEADER 0 HEADER)
list(GET KERNEL 0 KERNEL)
get_filename_component(INC "${HEADER}" DIRECTORY)
get_filename_component(LIB "${KERNEL}" DIRECTORY)
add_library(forge_occt SHARED
  src/bridge.cpp
  src/operations.cpp
  src/inspection.cpp
  src/topology.cpp
  src/overlay.cpp
  src/sections.cpp
  src/shell.cpp
)
target_compile_features(forge_occt PRIVATE cxx_std_17)
target_compile_options(forge_occt PRIVATE /EHsc /utf-8 /bigobj)
target_include_directories(forge_occt PRIVATE include "${INC}")
target_link_directories(forge_occt PRIVATE "${LIB}")
target_link_libraries(forge_occt PRIVATE TKDESTEP TKXCAF TKCAF TKLCAF TKCDF TKDE TKXSBase TKShHealing TKMesh TKOffset TKFillet TKBO TKBool TKPrim TKTopAlgo TKGeomAlgo TKBRep TKGeomBase TKG3d TKG2d TKMath TKernel)
install(TARGETS forge_occt RUNTIME DESTINATION bin)
