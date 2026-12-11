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

All credit for the layer itself goes to the larp and VODKA authors. Send fixes and
reports for this fork here, not upstream. A fix that also helps upstream is
welcome there too, under the upstream project's own rules.
