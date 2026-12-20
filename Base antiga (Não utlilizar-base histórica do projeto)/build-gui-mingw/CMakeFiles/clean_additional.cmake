# Additional clean files
cmake_minimum_required(VERSION 3.16)

if("${CONFIG}" STREQUAL "" OR "${CONFIG}" STREQUAL "Release")
  file(REMOVE_RECURSE
  "CMakeFiles\\nes2gbc-gui_autogen.dir\\AutogenUsed.txt"
  "CMakeFiles\\nes2gbc-gui_autogen.dir\\ParseCache.txt"
  "nes2gbc-gui_autogen"
  )
endif()
