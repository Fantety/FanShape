# Third-party components

**InduForge uses Open CASCADE Technology (OCCT) 8.0.2, © OPEN CASCADE SAS, under the GNU LGPL 2.1 with the Open CASCADE exception.** Read `LICENSE_LGPL_21.txt` and `OCCT_LGPL_EXCEPTION.txt`. The MIT license for InduForge does not replace these terms.

Release builds use unmodified OCCT, dynamically linked. Obtain the matching `OCCT-8.0.2-source.tar.gz` from the same GitHub release, or run `npm pack induforge-occt-source@VERSION` with the version shown in `manifest.json`. The source package includes build configuration. Upstream: https://github.com/Open-Cascade-SAS/OCCT/tree/83f9abe9477af36e4ca218e1468068aed052779f . Local Windows development can instead use the [combined SDK](https://github.com/Open-Cascade-SAS/OCCT/releases/tag/V8_0_2).

`runtime/libraries.txt`, relative to the CLI, lists the shared libraries. You can replace OCCT in `runtime/bin` with an ABI-compatible build, including for debugging modifications. Verification reports changed hashes but is not enforced at startup. macOS may require local re-signing of modified libraries. Cargo dependency versions, licenses and sources are in `cargo.json` with notices under `rust/` in binary packages.

Additional components are listed by import name. The combined Windows SDK uses more dependencies than the minimal release build.

| Import | Component | License / source |
| --- | --- | --- |
| `VCRUNTIME*.dll` | Microsoft Visual C++ Runtime | [Microsoft redistributable terms](https://visualstudio.microsoft.com/license-terms/) |
| `VCOMP*.dll` | Microsoft OpenMP Runtime | [Microsoft redistributable terms](https://visualstudio.microsoft.com/license-terms/) |
| `avcodec-*.dll` | FFmpeg 3.3.4 shared | `ffmpeg-LICENSE.md`, `ffmpeg-COPYING.LGPLv2.1`, [source](https://github.com/FFmpeg/FFmpeg/tree/n3.3.4) |
| `FreeImage.dll` | FreeImage 3.18.0 | `freeimage-license.txt`, [source](https://freeimage.sourceforge.io/download.html) |
| `freetype.dll` | FreeType 2.13.3 © 2024 The FreeType Project | `freetype-FTL.txt`, [source](https://github.com/freetype/freetype/tree/VER-2-13-3) |
| `openvr_api.dll` | OpenVR 1.14.15 | `openvr-LICENSE.txt`, [source](https://github.com/ValveSoftware/openvr/tree/v1.14.15) |
| `tbb*.dll` | oneTBB 2021.13.0 | `oneTBB-LICENSE.txt`, [source](https://github.com/uxlfoundation/oneTBB/tree/v2021.13.0) |
| `jemalloc.dll` | jemalloc | `jemalloc-copyright.txt`, [source](https://github.com/jemalloc/jemalloc) |
