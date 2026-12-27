cmake_minimum_required(VERSION 3.24)
project(FanShapeBridge LANGUAGES CXX)
file(GLOB_RECURSE HEADER "${SDK}/Standard_Version.hxx")
if(WIN32)
  file(GLOB_RECURSE KERNEL "${SDK}/TKernel.lib")
else()
  file(GLOB_RECURSE KERNEL "${SDK}/libTKernel${CMAKE_SHARED_LIBRARY_SUFFIX}")
endif()
if(NOT HEADER OR NOT KERNEL)
  message(FATAL_ERROR "OCCT headers or shared libraries missing in ${SDK}")
endif()
list(GET HEADER 0 HEADER)
list(GET KERNEL 0 KERNEL)
get_filename_component(INC "${HEADER}" DIRECTORY)
get_filename_component(LIB "${KERNEL}" DIRECTORY)
add_library(forge_occt SHARED
  src/bridge.cpp
  src/operations.cpp
  src/mesh.cpp
  src/inspection.cpp
  src/reference.cpp
  src/topology.cpp
  src/overlay.cpp
  src/structure.cpp
  src/sections.cpp
  src/sweep.cpp
  src/spline.cpp
  src/shell.cpp
  src/clearance.cpp
)
target_compile_features(forge_occt PRIVATE cxx_std_17)
if(MSVC)
  target_compile_options(forge_occt PRIVATE /EHsc /utf-8 /bigobj)
elseif(APPLE)
  set_target_properties(forge_occt PROPERTIES INSTALL_RPATH "@loader_path")
  target_link_options(forge_occt PRIVATE -Wl,-headerpad_max_install_names)
else()
  set_target_properties(forge_occt PROPERTIES INSTALL_RPATH "$ORIGIN")
endif()
target_include_directories(forge_occt PRIVATE include "${INC}")
target_link_directories(forge_occt PRIVATE "${LIB}")
target_link_libraries(forge_occt PRIVATE TKDESTEP TKXCAF TKCAF TKLCAF TKCDF TKDE TKXSBase TKShHealing TKMesh TKOffset TKFillet TKBO TKBool TKPrim TKTopAlgo TKGeomAlgo TKBRep TKGeomBase TKG3d TKG2d TKMath TKernel)
install(TARGETS forge_occt RUNTIME DESTINATION bin LIBRARY DESTINATION bin)
