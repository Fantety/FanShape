# Open CASCADE Technology 8.0.2 — corresponding source

This optional source-only package contains the unmodified Open CASCADE Technology sources from OPEN CASCADE SAS under LGPL 2.1 with the Open CASCADE exception. See LICENSE and OCCT_LGPL_EXCEPTION.txt, plus the original notices in the archive. InduForge build helpers are MIT licensed. No patches were applied. The source is not downloaded by the MCP launcher.

Check `occt-source.json` for the upstream OCCT commit and archive SHA-256. To rebuild, extract `OCCT-8.0.2-source.tar.gz`, then run `cmake -S OCCT-83f9abe9477af36e4ca218e1468068aed052779f -B build -C occt-config.cmake -DCMAKE_BUILD_TYPE=Release -DINSTALL_DIR=/absolute/sdk`, `cmake --build build --config Release --parallel` and `cmake --install build --config Release`. On Windows use an x64 MSVC generator. Replace matching OCCT libraries under `runtime/bin` with ABI-compatible copies. On macOS sign modified files locally before use.
