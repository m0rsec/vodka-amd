# FSR Ray Regeneration in vodka-amd: hand-off notes

Branch: `ray-regeneration` (based on `vodka-amd` at the v0.7.0 merge, 74b1d7c).
Goal: AMD's learned denoiser (FSR "Redstone" Ray Regeneration) for the title's ray-traced
reflections, as the AMD counterpart of VODKA's DLSS Ray Reconstruction (`crates/larp-gpu/src/rr.rs`).
Why: at upscaled render sizes the title's reflections are low resolution, noisy and ghost
(the title smooths them over many frames), and thin geometry such as power cables shimmers.

**Status: phases 1 and 2 of 4 are done; phase 3 denoises the reflections (off by default; `LARP_FSR_RAYREGEN=2`) and is being tuned.**
Off by default; with `LARP_FSR_RAYREGEN` unset the build behaves exactly like `vodka-amd`.

## Hardware

- Needs an **RX 9000 series card** (RDNA 4), D3D12 SM 6.6, Windows 11 reported
  (`denoising.md`, "Requirements"). Develop and test on the **RX 9070 XT + 9800X3D** PC.
- On RDNA 3 (the RX 7900 GRE PC) the runtime refuses the context, and the probe says so.
  Phase 2 (finding the title's reflection textures) does not need RDNA 4 and can be done on
  either PC.

## Picking it up on the 9070 XT PC

1. `git fetch fork && git switch ray-regeneration` (fork = github.com/m0rsec/vodka-amd).
2. Get `amd_fidelityfx_denoiser_dx12.dll` from the FSR SDK **v2.4.0** release
   (GPUOpen-LibrariesAndSDKs/FidelityFX-SDK, `Kits/FidelityFX/signedbin/`). Use that release's
   `amd_fidelityfx_loader_dx12.dll` with it. Put both in the `LARP_FSR_PATH` folder next to
   the upscaler and frame generation DLLs. Don't commit DLLs (README: none are redistributed).
3. Build as usual, then run with `LARP_FSR_RAYREGEN=probe` in the env file.
4. In `play.log`, look for:
   - `FidelityFX loader ...; ray regeneration versions X`: the runtime sees the denoiser.
   - `FSR Ray Regeneration probe: a denoiser context (indirect specular) was made` (success,
     with the provider version and memory use) or `...the runtime refused...` (with the code).
   If it is refused on the 9070 XT, check that Proton reports Windows 11 to `vodka.exe`
   (the launch layer sets `HKCU\Software\Wine\AppDefaults\vodka.exe` Version=win11), and try
   `PROTON_FSR4_UPGRADE=1`. Whether the denoiser runs under vkd3d-proton at all is the first
   open question.

## How AMD's denoiser differs from DLSS Ray Reconstruction

DLSS RR takes the **finished noisy frame** plus guides and upscales it. AMD's denoiser
(`ffx_denoiser.h`, API 1.2.1) takes **each ray-traced signal separately at render size,
before compositing**. For reflections that is the indirect specular signal:

- input: RGB = noisy reflection radiance, A = ray hit distance; output: denoised, same layout.
- shared guides (`ffxDispatchDescDenoiser`): signed linear depth; motion vectors (RG =
  previous UV - current UV, B = linear depth delta); normals (RG octahedral, B linear
  roughness, A material type 0-3); specular albedo and diffuse albedo (sqrt-encoded unless
  `NON_ENCODED_ALBEDO`); jitter in pixels; camera position delta; view and unjittered
  projection matrices (row-major, row vectors); linear depth bounds; render size;
  frame index (previous + 1, anything else resets history).

So the port hooks **inside** the frame, between the title's reflection trace and its
composite, not at the upscaler as DLSS RR does.

## What VODKA already has that the port reuses

- `crates/larp-game/src/lib.rs`, `KnownBuild::denoiser_filters` / `denoiser_histories`:
  code patches that turn off the title's reflection spatial filter, blur, and history
  (history length 1, camera cut each frame). With these applied, the title composites the
  raw noisy reflections, which is where our denoised output goes.
- `crates/larp-gpu/src/rr.rs` and `rr/convert.rs`: guides already made from the title's
  G-buffer: diffuse albedo, specular albedo (`EnvBRDFApprox2`), world normals (decoded from
  24-bit octahedral) and linear roughness (`1 - gloss`). AMD wants them packed differently
  (normals and roughness in one texture, albedo sqrt-encoded): a small repack pass, or a
  variant of the convert shaders.
- `crates/larp-gpu/src/draw.rs`, `observe_rr_dispatch`: the title's compute shader
  `63381c3250b287fa` binds the **specular hit distance** (table slot 56); `71883e40620a567a`
  carries the camera's view words (`rr::note_view`). These are the starting points for
  finding the reflection pass.
- `crates/larp-gpu/src/ffx.rs`: the FidelityFX loader, now also loading the denoiser.

## Phases

1. **Bindings and probe (done).** `crates/larp-gpu/src/rrgen.rs`: the API's structures,
   layouts checked against the SDK's C headers with clang (compile-time asserts), library
   loading, and a startup probe (`LARP_FSR_RAYREGEN=probe`).
2. **Find the reflection signal (either PC).** From `63381c3250b287fa` (its hit-distance
   binding), identify the noisy reflection radiance texture the trace writes and the pass
   that composites it. Log their formats and sizes, and check whether they're at render size
   or a fraction of it (the "low resolution" the user sees). Confirm the radiance and hit
   distance can be combined into RGB+A (or copy them into one RGBA16F texture).
3. **Dispatch (9070 XT).** `LARP_FSR_RAYREGEN=1`: apply the title's denoiser patches as RR
   does, then after the trace pass and before the composite, record one denoiser dispatch
   (indirect specular) with the guides, writing into the texture the composite reads.
   Create the context once at the reflection target's size (not per frame). Reset history
   on camera cuts. Linear depth comes from the title's depth and the projection; the camera
   delta comes from the view words.
4. **Tune and expose.** A settings entry (`ray_regeneration`, off/on) next to
   `ray_reconstruction`; key/value tuning (`STABILITY_BIAS`, `DISOCCLUSION_THRESHOLD`);
   measure the cost; README section.

## Phase 2 findings (one captured frame, native 2560x1440, FSR Native AA)

Probe on the RX 9070 XT (GE-Proton 11-16, vkd3d-proton, RADV): context made, denoiser 1.2.1,
461 MB at 2560x1440. (`runs` prints `?`: the provider-version query does not answer for the
denoiser context; cosmetic.)

The title's reflection chain, in order (all compute; DXGI formats in brackets):

1. `7168dd781ca7efb9` CS_RayPrePass_Opaque_SSR: writes the **hit distance**, 1280x720 [41 R32_FLOAT].
2. `03e3e26783a5799b` CS_RayBudgeting_Cull_RayBinning, then `6d7fe7745ab9c6d8`
   RaytraceVBuffer_RayBinning_ShaderBinning_Mixed_WithFar: the trace (reads the hit distance).
3. About eight shading shaders, one per material bin (`2bf91065944bcff4`, `b2ff2ef0d6c98dd7`,
   `6a19b6c520023886`, `a7d9b706b3465142`, `f32e9279590aa073`, `501f0865fdf45dfd`,
   `9cfd9c092e1d5a97`, `2582aab1c7e668e5`): write the **reflection radiance**, 1280x720
   [26 R11G11B10_FLOAT]. It is **sparse**: only the pixels the budget gave a ray hold light.
4. `63381c3250b287fa` SpatialFilter_Std and `ff6fdf23ce0b9048` SpatialFilter: read the radiance
   (s1+64) and hit distance (s1+56) plus half-res guides (s1+16 1280x720 [34 R16G16_FLOAT],
   s1+24 and s1+32 1280x720 [42 R32_UINT], s1+40 2560x1440 [44], s1+48 2560x1440 [87]); write
   2560x1440 [26] (s1+72) and 2560x1440 [10 R16G16B16A16_FLOAT] (s1+80; only its top-left
   1280x720 held data at the end of the frame, sparse in R: likely a ray mask).
5. `71883e40620a567a` TemporalResolve2_Opaque_FrameStatistics: reads both (s1+104, s1+16) and
   accumulates over frames; the composite follows.

So the reflections are **traced at half resolution even at native** (1280x720 for 2560x1440):
the "low resolution" seen in game. Resource ids in a capture change per run; the shader hashes
and table slots are what to key on.

Phase 3 options:
- **A (recommended first try):** denoise at half resolution, before SpatialFilter: pack radiance
  (RGB) and hit distance (A) into one 1280x720 RGBA16F, make the context at 1280x720, feed
  guides at that size (the half-res ones SpatialFilter already binds may serve; else downsample
  depth/normals/motion), write the result back into the radiance texture. The title's spatial
  upsample and temporal resolve then work on a clean signal (its history can stay at first).
- **B:** denoise at full size after an upsample: needs the sparse signal filled first, and loses
  the title's half-res guides.
- Main risk for both: the input is sparse (ray budget), while AMD's denoiser expects one sample
  per pixel. Check how it handles empty pixels, or fill them first (the title's own fill is the
  spatial filter).

## Phase 3 findings (native 2560x1440, FSR 4.1.2 Native AA)

3a (gather) and 3b (denoise) work: the denoiser runs at the reflections' 1280x720 before the
title's own SpatialFilter, writes back into the title's radiance, and keeps the picture intact.
Diagnostics builds add:

- **F11** turns denoising off and on while `LARP_FSR_RAYREGEN=2`, to compare.
- **Raw dump**: touch a file named `rrgen` in the capture folder (`LARP_CAPTURE`). The next
  denoised frame writes the title's radiance and hit distance, the six packed guides, the
  denoiser's output and the written-back radiance as `rrgen-<frame>-<name>-<w>x<h>-f<fmt>.raw`.
- **`LARP_RRGEN_KEYS`**, e.g. `max_radiance=8,clip_k=50`, overrides the denoiser's float
  settings (`normal_strength`, `stability_bias`, `max_radiance`, `clip_k`, `kernel_relaxation`,
  `disocclusion`). Every launch logs the defaults: 1, 1, 65504, 50, 0, 0.01.

What the dumps showed:

- The radiance is dense, not sparse: under 1% of texels have no hit. It is noisy, with rare
  very bright speckles (around 50-70 where the median is 0.1). The guides are in range.
- With the defaults, once history settles, the denoiser keeps energy and colour (98-101%).
- `clip_k` is a standard-deviation clip: lower is stricter. `clip_k=4` collapsed highlights
  to about 1 and shifted their colour.
- With denoising on, rough floors lit by a window take a cool lilac sheen that stock does not
  have. The denoiser keeps the colour, so the likely cause is the title's later filters:
  they discard the bright speckles as noise, but the denoised, spread-out energy passes
  them. Candidates: cap `max_radiance`, or bypass the title's filters (next).
- Reflections are sharper than stock. The dark specks at a rug edge are also in stock.
- Wires and other non-reflective detail are untouched: this denoiser does not upscale or
  anti-alias, unlike DLSS RR. Wire shimmer at FSR Performance is FSR 4's.
- The stock game has a fuzzy halo around objects. The next step is to bypass the title's own
  reflection filters (as the DLSS RR path's `denoiser_filters`/`denoiser_histories` do), so
  the denoiser's output reaches the picture directly.

## Open questions

- Does the denoiser run under vkd3d-proton/RADV on RDNA 4? (Phase 1 answers this.)
- Is the title's reflection trace at render size, or half/quarter size? AMD's denoiser
  wants render size; a lower-res signal may need an upsample first, or a context made at that size.
- Material type: the title's G-buffer may have a material ID to map onto AMD's 0-3, or use 0.
- Hit distance format: AMD expects world-space distance in A; check the title's units.
- Order against FSR upscaling: the denoiser runs at render size, before FSR, so FSR then
  upscales the cleaner picture.

## Testing rules (from the user)

- Frame generation stays off. Don't change in-game settings for tests; use env variables.
- Keep the user's saves: the save folder is a symlink to a shared Syncthing save, backed up
  before every launch.
