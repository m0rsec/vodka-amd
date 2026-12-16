# vodka-amd

vodka-amd is an unofficial AMD fork of [VODKA](https://github.com/skuza-oss/vodka) (by
**skuza**), itself a fork of `larp`, an Xbox Series compatibility layer. It runs the title
from a copy you supply. This fork makes VODKA render correctly on AMD Radeon RDNA 3 and
RDNA 4 cards, gets FSR 4 working, and is built and tested on **Linux under Proton**.

**This repository contains no original game files, game code, game assets, saves,
caches, DLLs or other binaries, and has no releases: build it from source.** Supply your
own copy of the Xbox Series title. The project is independent of the title's developer
and publisher, and is not affiliated with or endorsed by VODKA or larp. Upstream's one
game screenshot (`.github/assets/`, not used by the build) is removed in this fork.

## Community & support

- Fixes and reports for this fork: [issues](https://github.com/m0rsec/vodka-amd/issues)
  and pull requests here, not upstream. Include your GPU, driver (Mesa version), Proton
  version and what you saw.
- Upstream VODKA, its community and its own support links:
  [skuza-oss/vodka](https://github.com/skuza-oss/vodka).

## Requirements

- **An AMD Radeon RDNA 3 or RDNA 4 card.** Tested on an RX 9070 XT (RDNA 4) and earlier
  on RDNA 3. Other AMD generations and other vendors are untested here; on NVIDIA, use
  upstream VODKA.
- **Linux** with Mesa's RADV driver, and Proton started through
  [umu-launcher](https://github.com/Open-Wine-Components/umu-launcher) (`umu-run`).
  Tested with GE-Proton 11, whose VKD3D-Proton provides Direct3D 12, so the Microsoft
  Agility SDK is not needed. **Windows is untested.**
- **AMD FidelityFX runtime DLLs, 4.1.x, which you supply yourself** (see below), for FSR.
  Without them the title uses its own upscaler, which renders below the output size.

## Quick start (Linux)

1. Build `vodka.exe` (see "Build from source").
2. This fork has no Linux launcher of its own, and neither has upstream VODKA. The tested
   setup borrows LarpCity's: copy the `linux/` folder from
   [larpcity/larp](https://github.com/larpcity/larp) (GPL-3.0) into the source tree (it
   is not committed here). One local change to its `run.sh`: remove its default of
   `LARP_UPSCALER=fsr` / `LARP_UPSCALER_SCALE=balanced` when `LARP_FSR_PATH` is set, so the
   `F10` menu decides those.
3. Copy `linux/config.example.env` to `~/.config/larp/linux.env` (or point
   `LARP_LINUX_CONFIG` at your own) and set at least:

   ```sh
   LARP_GAME_EXE="/path/to/the/title/executable"
   LARP_HOME="/path/outside/the/repo"
   LARP_LINUX_GPU="amd"
   LARP_FSR_PATH='Z:\path\to\your\fsr'   # your FidelityFX DLLs, as a Wine path
   LARP_RESOLUTION="2560x1440"              # any WIDTHxHEIGHT from 640x360 to 7680x4320
   ```

4. Run `linux/run.sh`. The first launch compiles shader pipelines from scratch and is slow.

Everything else (window mode, frame-rate cap, upscaler and its render size, frame
generation, post effects) is in the in-game `F10` menu, which saves it to `settings.ini`
in `LARP_HOME`. A value set in `linux.env` overrides the menu and locks that row, so leave
out what you want to change in game. The output size is the exception: it has no
`settings.ini` entry, so set it with `LARP_RESOLUTION`.

### FidelityFX (FSR) DLLs

**This repository contains no DLLs and does not redistribute any.** FSR needs AMD's
FidelityFX runtime DLLs (`amd_fidelityfx_loader_dx12.dll`,
`amd_fidelityfx_upscaler_dx12.dll`, `amd_fidelityfx_framegeneration_dx12.dll`), obtained
by you from AMD under AMD's license terms, in the folder `LARP_FSR_PATH` names.

- Use a **4.1.x** runtime. With 4.0.3 the runtime refused the title's FSR version
  (result 6), which left a black 3D picture with only the HUD on top. This fork retries
  without the title's version, so 4.0.3 works too, but 4.1.x accepts it outright.
- Check `play.log` for `FSR: the title's upscaler context made ... runs="4.1.x"`. If it
  says `FSR not there` or `context was not made`, FSR is not running and the title falls
  back to its own upscaler, which renders below the output size: the picture looks soft
  and "not native" whatever the render-scale setting says.
- On RDNA 3 the 4.1.x runtime also offers FSR 4 (without RDNA 4's FP8 hardware, so it
  costs more per frame). This is untested here.

## Performance

Measured on an **RX 9070 XT 16 GB** + **Ryzen 7 9800X3D**, Linux, GE-Proton 11 (RADV),
**2560x1440** windowed, **FSR 4.1.2 at native render size**, **hardware ray tracing on**,
**frame generation off**, frame-rate cap 120. The same hand-played run in both, in-game
frames only (menus left out), from the layer's own `play.log` fps lines:

| Build | Average fps | Median | Lowest |
| --- | ---: | ---: | ---: |
| **vodka-amd** (VODKA v0.6.0 base) | **53.2** | **52.5** | **45.0** |
| LarpCity Neo Test 6, Windows AMD build under Proton | 46.6 | 41.9 | 34.2 |

**Disclaimer:** these are single, self-measured runs on one machine, not a standard
benchmark, and not comparable with other projects' published numbers, which use other
scenes, settings and hardware. Treat differences under about 10% as noise. The Neo run
was its first, so it was still compiling shader pipelines early on; vodka-amd's cache was
warm.

Per frame, the layer's own CPU work ("preparing" in the log) averaged 4.6 ms in vodka-amd
against 5.5 ms in Neo, while vodka-amd drew about 30% more per frame. That is VODKA's
CPU-side work (fewer command-list submissions, lock-free descriptor paths, fat LTO), plus
v0.6.0's streaming-stall fixes, which fit its higher lowest fps.

### On an RDNA 3 card

For an RDNA 3 card (weaker at ray tracing), the levers in order of effect: make sure FSR
actually runs (see "FidelityFX (FSR) DLLs"), use FSR Quality or Performance rather than native, then cut ray
tracing (`LARP_RT=off` traces against an empty scene, so ray-traced shadows go away;
or lower the ray-traced shadow rows on `F10`'s untested page). Untested on RDNA 3 here.

## Diagnosing long frames

Keep the shader cache when updating. The first launch takes longer, and on AMD the first
runs compile pipelines from scratch (see "Limitations").

The log (`play.log` in `LARP_HOME`) reports frame intervals of 65 ms or more after
startup: search for `hitch: frame interval`. Times are in milliseconds. The preparation,
wait and presentation counters can overlap, so adding them can overstate the delay. To
check FSR, search for `FSR:` (see "FidelityFX (FSR) DLLs").

Optional environment variables for troubleshooting, from upstream. Restart the game
after changing one.

| Variable | Effect |
| --- | --- |
| `LARP_HITCH_MS=100` | Log frames of 100 ms or longer. Set to `0` to disable these reports. |
| `LARP_HOST_RAM_FLOOR_MB=768` | Skip new optional GPU copies when free system memory drops below 768 MiB. Off by default. Host copies may take more memory and run slower. |
| `LARP_THIN_PRIORITY=normal` | Restore the previous translator thread priority and Windows power policy. |
| `LARP_THIN_PRIORITY=normal-unthrottled` | Keep translator threads at normal priority while requesting the same Windows power policy as the default demand mode. Use this to test priority inheritance separately from power throttling. |
| `LARP_BG_ECORES=0` | Disable background efficiency-core placement on hybrid CPUs. |
| `LARP_ADAPTIVE_MIP_LIMITS=1` | Experimental. Allow up to four times as many texture requests per frame after two slow frames. Keeps the game's page budget and returns to normal under RAM or VRAM pressure. Off by default. |
| `LARP_IN_WORLD_PIPELINE_WORKERS=2` | Limit pipeline workers after startup to two, capped by the startup worker count. |
| `LARP_LAZY_PIPELINES=1` | Skip replay of the full pipeline list. Compute, bake, cull and previously used graphics pipelines still load at startup. Leave it off for the smoothest first visit to a scene. |
| `LARP_PIPELINE_BANNER=startup` | Show compilation progress only during startup. |
| `LARP_KEEP_GRAPHICS_PIPELINES=base` | Keep extra base pipelines in RAM. `all` adds quad variants. Both can increase startup time and memory use. |
| `LARP_RT=off` | Trace rays against an empty scene: no ray-traced shadows, much less GPU time. |

Scheduling, pipeline retention and long-frame diagnostics incorporate work from
[recompdev/Tequila v0.1.0](https://github.com/recompdev/tequila/tree/b1bafc74a939a183e36f98b175cb277c15a50b1f)
under the GNU GPL.

## Build from source

On Linux, cross-compiled for Windows with
[cargo-xwin](https://github.com/rust-cross/cargo-xwin). Install Rust via rustup (this
checkout pins its toolchain in `rust-toolchain.toml`) and add the
`x86_64-pc-windows-msvc` target, then `cargo install cargo-xwin`; clang/clang-cl and lld
come from your distribution.

The Opus sources include `<Intsafe.h>`, which the SDK cargo-xwin downloads has only as
`intsafe.h`; on a case-sensitive filesystem add a one-line alias header in a folder of
its own (`#include <intsafe.h>` in a file named `Intsafe.h`) and pass it with `CL`:

```sh
export RUSTFLAGS="-C target-cpu=x86-64-v3"                        # your CPU target, see below
export CL="-I/path/to/alias-folder /clang:-march=x86-64-v3"       # the alias, and the same target
cargo xwin build --profile release -p larp --target x86_64-pc-windows-msvc --xwin-arch x86_64
```

The CPU target is yours to choose: `x86-64-v3` (AVX2) is what upstream's Windows
releases use and what this fork was tested with; `native` builds for the machine you
build on only. A lower target (or none) should run on older CPUs but is untested
here. Keep the `-march` in `CL`
the same as `target-cpu`: clang-cl, unlike MSVC, needs it to compile the C sources'
SIMD intrinsics for that target.

This writes `target/x86_64-pc-windows-msvc/release/vodka.exe` and compiles the
replacement shaders into `target/shader-replace/`. The launcher (`launcher/`) and the
Windows packaging script (`scripts/build-release.ps1`) are upstream's and untested here.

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

### 16:9 HUD on any screen (`LARP_HUD_16_9=1`)

Off by default. With it on, the HUD and menus are laid out exactly as on a 16:9 screen
and drawn centred, while the 3D picture still fills the screen: on an ultrawide
(tested 5120x1440) the HUD sits in the middle 16:9 area and the sides show more of the
world; on a taller screen (tested 1400x1050, 4:3 CRT) the HUD spans the width and is
centred top to bottom. Markers drawn over the world (waypoints, map icons) may sit
slightly off on a non-16:9 screen.

Rendering wider than 4096 pixels (a 5120-wide screen at FSR native) showed a dark strip
on the right and blocky ground; a render size under 4096 wide (FSR Performance at
5120x1440) avoids it.

### Frame-rate caps above 60

The title asks for a 1/60 s frame interval whatever its own cap says. A cap above 60
(the `F10` menu's 120 or 240, or `LARP_FRAME_RATE` up to 1000) shortens that interval.
The title was made for 30 to 60, so watch for physics, animation or cutscene timing
problems above 60; none were seen in the testing above.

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
- **Upstream's NVIDIA-only features** (DLSS, Reflex, Streamline frame generation and
  the like) do nothing on AMD. Use FSR.
- **Performance.** Long sessions on RDNA 3 showed occasional
  multi-second GPU stalls; they have not been seen on RDNA 4 so far but were not
  investigated further. If you want the supported AMD path, use
  [LarpCity's AMD build](https://github.com/larpcity/larp/releases).

## Known issues / to do

- **Frame generation** (FSR 3.1.6 frame generation) starts, but has had no testing in
  this fork, and the fps lines may or may not count generated frames. Leave it off
  for comparable numbers.
- With `LARP_HUD_16_9=1`, world markers may be slightly off on non-16:9 screens.
- The warm pipeline manifest is NVIDIA's (see above), so first runs compile pipelines.
- Windows: untested.

## License and credits

vodka-amd is licensed under **GPL-3.0-or-later**, the same as VODKA and larp; see
[LICENSE](LICENSE) for the full text. It is a modified version of VODKA: the changes are
listed under "Changes from upstream" above and dated in this repository's git history
(modifications by m0rsec, 2026). Third-party source in `third-party/` (libdeflate, Opus)
keeps its own upstream license and notices (`COPYING` in each folder). This repository
has no binary releases; anyone who distributes a binary built from it must provide the
complete corresponding source for that build under the GPL ([GPLv3 section
6](https://www.gnu.org/licenses/gpl-3.0.html#section6)).

Not included and not covered by this license: AMD FidelityFX and any other runtime you
supply yourself, under its own vendor's terms; and the title itself, which you must own.

### This fork

- **VODKA**, by **skuza** and contributors, is the direct base of this fork.
  [skuza-oss/vodka](https://github.com/skuza-oss/vodka).
- The AMD fixes and performance changes ported here come from **larpcity/larp** and its
  contributors (including **snakeed**'s PRs #5404, #5407 and #5409) and
  **iceboerg00/larp-amd**; each commit names its source.
  [larpcity/larp](https://github.com/larpcity/larp),
  [iceboerg00/larp-amd](https://github.com/iceboerg00/larp-amd).
- **LarpCity Neo** (larpcity/larpcity-neo) was the comparison build in the performance
  table, run unmodified from its official release.

### Upstream VODKA's credits

Carried over from VODKA's README, as the work this fork is built on:

- **VIctory**, by Marvisak and contributors, provides the original Xbox Series compatibility layer. [VIctory](https://github.com/Marvisak/VIctory).
- **XCL**, by ivall and contributors, served as a reference for title behavior. The resulting fixes were written in VIctory's code. [XCL](https://github.com/ivall/xcl).
- **Darner**, by TrustNo1 and contributors, provided mouse and keyboard bindings, 1:1 mouse look, map and menu hooks, and post-processing shader/hook strips (`depth_of_field`, `vignette`, `aim_vignette`, `dark_edges`, originally by way of VIda and ZiZc3's VI-Patch) ported from `v2026.12.04.01`. Darner also provided the benchmark baseline. [Darner](https://git.gtahub.st/TrustNo1/Darner).
- **larp (CNF build)** and its contributors provided the direct source base for this fork. [roystonfernz21/CNF larp](https://github.com/roystonfernz21/CNF-larp-GTA-6).
- **Community Enhanced larp** (`gamingwithhomie/larp`) and its contributors provided several ported correctness, stability, performance, and screen-effect toggles (save recovery, indirect-record validation, BC7 dictionary decoding, GPU buffer sync/readback, `Wait32BitValueX` mask, Chapter 1 hang fix, upload deduplication, VRAM/RT/query optimizations, and PR #591 screen-effect wiring). [gamingwithhomie/larp](https://github.com/gamingwithhomie/larp).
- **VI-Ultrawide**, by outcome, provides ultrawide and any-resolution support with a scaled HUD (v0.1.9, built in as `crates/larp-ultrawide`). [outcome/VI-Ultrawide](https://github.com/outcome/VI-Ultrawide).
- **Universal MFG-Unlocker** (`dashdogy/MFG-Unlocker`), downloaded on demand with pinned SHA-256 verification by the launcher and `scripts/get-runtimes.ps1`, unlocks native Streamline DLSS Frame Generation on RTX 20/30/40 GPUs. [dashdogy/MFG-Unlocker](https://github.com/dashdogy/MFG-Unlocker).
- **OceanDrive**, by SpaYco and contributors (GPL-3.0), provided async depth-tested geometry / depth-only / shadow / quad-mask PSO compilation, slow PSO stall diagnostics, Series S native TAAU upscaler fallback, and automatic NVIDIA shader-heap profile setup. [OceanDrive](https://oceanport.site/SpaYco/OceanDrive).
- **Upstream `larpcity/larp`** contributors (GPL-3.0-or-later) provided dozens of ported CPU/GPU/DXR/shader/correctness improvements integrated across `v0.3.0`–`v0.4.0` (including `#930`, `#1017`, `#1092`, `#1127`, `#1140`, `#1400`, `#1403`, `#1418`, `#1432`, `#1436`, `#1437`, `#1444`, `#1447`, `#1459`, `#1465`, `#1477`, `#1526`, `#1549`, `#1585`, `#1640`, `#1679`, `#1684`, `#1700`, `#1712`, `#1713`, `#1716`, `#1717`, `#1719`, `#1735`, `#1755`, `#1769`, `#1774`, `#1818`, `#1820`, `#1837`, `#1860`, `#1864`, `#1874`, `#1965`, `#2458`, `#3096`, `#3121`, `#3145`, `#3251`, `#3531`). [larpcity/larp](https://github.com/larpcity/larp).
- **GIMZZY** (`GimzzyLarpSrcV3.0.0`, GPL-3.0-or-later) provided the audio crackling fix suite (MMCSS `"Pro Audio"` + `THREAD_PRIORITY_TIME_CRITICAL`, x86_64 MXCSR FTZ+DAZ denormal flushing, 60 ms XMA decoded-ahead lead buffer, pooled XMA/Opus buffers, non-blocking refill, 50 ms dry-hold), RAM/VRAM leak & settle-hitch cures (`drivercache` NVIDIA DXCache working-set trimmer, `sweepfree`, `cardwait`, placed-view shape ring & descriptor normalization), GPU overlap/RT improvements (`sendprep`, `placeline`, `cullfirst`, `LARP_RT_FAST_TRACE`), and `larp-shader` passes (`meshexact`, `interphigh`, `f16native`).
- **DropItLikeItsHot** (`RicerBoy/DropItLikeItsHot`, GPL-3.0-or-later), **MiniXS** (`Androtim/MiniXS`, GPL-3.0-or-later), and **Boxon** (`CaullenOmdahl/Boxon`, GPL-3.0-or-later) provided `LARP_FILLED_LEVELS` (`#764`), the `descriptor::remake` / `with_host_or_pending` fixes (`#469`/`#471`), 64-way address-striped `watch.rs` + 4 KiB dirty tracking + 2 MiB `cold_skip` + hybrid `frame.rs` spin-sleep + dynamic MMCSS `"Games"` worker boost (`MiniXS #482`).

Send fixes and reports for this fork here, not upstream. A fix that also helps upstream is
welcome there too, under the upstream project's own rules.
