# vodka-amd: fork notice

This branch is an unofficial fork of [skuza-oss/vodka](https://github.com/skuza-oss/vodka)
(GPL-3.0), itself a fork of [larpcity/larp](https://github.com/larpcity/larp) (GPL-3.0).
It is not affiliated with or endorsed by either project, or by the game's developer or
publisher.

## What it contains

Only source code under GPL-3.0, the same as upstream. Like upstream, it contains no game
files, game code, game assets, saves, shader caches, or proprietary SDK binaries. You
supply your own legally obtained copy of the title. Upstream's one game screenshot
(`.github/assets/`, not used by the build) is removed in this branch.

## Testing status

Tested only on Linux under Proton (VKD3D-Proton, RADV) on an RDNA3 card. **Not
verified on Windows.** It may work there like upstream, but nobody has checked yet.
Testers and contributors are welcome, on Windows or other GPUs. If you find a
fix, open a pull request. If you only have a report, open an issue with your GPU,
driver and what you saw.

## Limitations: not necessarily better than LarpCity's AMD build

VODKA is built and tuned for NVIDIA. This fork makes it render correctly on AMD. It does
not make VODKA's NVIDIA-specific work apply to AMD:

- **Wave size.** NVIDIA runs 32-lane waves. RDNA under VKD3D-Proton reports 64, so the
  shader translator takes its wave64 lowering path. Upstream does not build or test
  that path. The partial-lane wave-sum fix in this branch patches one known gap; others
  may remain.
- **Replacement shaders.** The HLSL in `shaders/replace/` was written and profiled on
  NVIDIA. On AMD it goes through DXIL -> VKD3D-Proton -> SPIR-V -> RADV/ACO, a different
  compiler with different register use and occupancy, so its speedups may be smaller,
  missing, or negative. One replacement (CS_FormulaOperation) had to come from larp
  because RADV read stale typed-UAV values between rounds.
- **Pipeline warm-up.** The warm pipeline manifest is keyed on the host wave size.
  Entries recorded on NVIDIA (wave32) do not match on AMD, so the first runs compile
  from scratch and take longer to load.
- **Descriptor heap.** AMD under Wine is held to the portable 1M view heap, which the
  replacement shaders are built for, even though RADV allows a larger one.
- **NVIDIA-only features** do not work on AMD: DLSS, DLSS Ray Reconstruction, DLSS
  Frame Generation via Streamline (including MFG-Unlocker), Reflex, NIS, the NVIDIA
  driver profile and shader cache handling, and Aftermath crash dumps. Use FSR or XeSS
  instead.
- **Performance.** In limited testing on one CPU-bound system, frame rates were about
  the same as LarpCity's AMD build. Long sessions showed occasional multi-second GPU
  stalls that are still being investigated. If you want the supported AMD path, use
  [LarpCity's AMD build](https://github.com/larpcity/larp/releases).

## Changes from upstream

AMD (RADV / VKD3D-Proton) fixes and CPU-side performance work, each ported from an
open-source GPL-3.0 project and credited in its commit message:

| Change | Source |
| --- | --- |
| 16-bit wave sums where not every lane runs, on 64-lane waves | larpcity/larp |
| Portable 1M view heap on AMD under Wine | larpcity/larp, iceboerg00/larp-amd |
| CS_FormulaOperation replacement shader (fixes deformed faces on RADV) | larpcity/larp (PR #183) |
| Optional startup movie skip (`LARP_SKIP_INTRO`, `LARP_SKIP_BINK`) | larpcity/larp |
| Batched region checks for constant fills at list close | larpcity/larp PR #5409 (snakeed) |
| Copies through a buffer use a reused heap | larpcity/larp PR #5404 (snakeed) |
| Release profile with fat LTO and one codegen unit | larpcity/larp PR #5407 (snakeed) |
| FSR on Proton: effect libraries loaded from `LARP_FSR_PATH`; the title's version retried | this fork (the loader search: also larpcity/larp) |
| Frame-rate caps above 60 (menu 120 / 240, `LARP_FRAME_RATE` up to 1000) | this fork, after larpcity/larp |
| Any `LARP_RESOLUTION` (`WIDTHxHEIGHT`, 640x360 to 7680x4320) | this fork |
| 16:9 HUD on any screen shape (`LARP_HUD_16_9=1`, off by default) | this fork |

FSR 4 on RDNA 4 needs the FidelityFX 4.1.x DLLs in `LARP_FSR_PATH`: the older 4.0.3 runtime refuses the
title's FSR version (black picture under the HUD); the retry above covers it, 4.1.x accepts it outright.

`LARP_HUD_16_9=1` lays the HUD and menus out as on a 16:9 screen and draws them centred: at the sides'
centre on a wider screen (the picture still the full width), across the width on a taller one (4:3).
Markers drawn over the world may sit slightly off on a non-16:9 screen.

All credit for the layer itself goes to the larp and VODKA authors. Send fixes and
reports for this fork here, not upstream. A fix that also helps upstream is
welcome there too, under the upstream project's own rules.
