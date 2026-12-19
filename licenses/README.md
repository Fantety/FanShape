# Third-party components

InduForge uses Open CASCADE Technology (OCCT) 8.0.2, © OPEN CASCADE SAS, via dynamically linked DLLs. The OCCT sources and the original combined Windows SDK are available at https://github.com/Open-Cascade-SAS/OCCT/releases/tag/V8_0_2 . See `LICENSE_LGPL_21.txt` and `OCCT_LGPL_EXCEPTION.txt`. Relative to the executable directory (the package root for portable, `bin/` for the skill), `runtime/dlls.txt` lists the runtime import closure. The local bridge is built from `native/occt-bridge`, separately from OCCT. The `runtime/bin` directory allows replacement of OCCT with an ABI-compatible build. Changes to the package will affect the integrity check.

The combined SDK brings in the following upstream components through the linked OCCT libraries. Versions below refer to the SDK directory names. `manifest.json` includes hashes and file version metadata when available.

| Component | License material | Upstream source or distribution |
| --- | --- | --- |
| FFmpeg 3.3.4, shared build | `ffmpeg-LICENSE.md`, `ffmpeg-COPYING.LGPLv2.1` | https://github.com/FFmpeg/FFmpeg/tree/n3.3.4 |
| FreeImage 3.18.0 | `freeimage-license.txt` | https://freeimage.sourceforge.io/download.html |
| FreeType 2.13.3 | `freetype-FTL.txt` | https://github.com/freetype/freetype/tree/VER-2-13-3 |
| OpenVR 1.14.15 | `openvr-LICENSE.txt` | https://github.com/ValveSoftware/openvr/tree/v1.14.15 |
| oneTBB 2021.13.0 | `oneTBB-LICENSE.txt` | https://github.com/uxlfoundation/oneTBB/tree/v2021.13.0 |
| jemalloc, SDK build without version information | `jemalloc-copyright.txt` | https://github.com/jemalloc/jemalloc |
| Visual C++ runtime and VCOMP140 | Microsoft binary redistributables, subject to the applicable Visual Studio terms | https://visualstudio.microsoft.com/license-terms/ |

Portions of this software are copyright © 2024 The FreeType Project (www.freetype.org). All rights reserved.

The SDK `ffprobe -version` reports `--enable-shared --disable-static --prefix=/d/build_ffmpeg/ffmpeg-3.3.4-64 --toolchain=msvc --arch=amd64 --disable-asm --disable-yasm --disable-swresample`. InduForge uses unmodified DLLs from the SDK for these transitive dependencies. It does not launch FFmpeg tools.

Both binary distributions include Cargo dependency versions, SPDX expressions and source links in `licenses/cargo.json`, with the crate notices in `licenses/rust`. The repository pins the dependency graph in `Cargo.lock`. No license for the project's own source has been selected. Before public redistribution, review the binary redistribution rights, third-party notices, embedded codec dependencies and corresponding source requirements for the supplied builds.
