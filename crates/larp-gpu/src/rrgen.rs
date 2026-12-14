//! AMD FSR Ray Regeneration (the FidelityFX denoiser, `amd_fidelityfx_denoiser_dx12.dll`,
//! FSR SDK 2.4.0, denoiser API 1.2.1): the AMD counterpart of [`crate::rr`]'s DLSS Ray
//! Reconstruction. Work in progress; see `docs/RAY-REGENERATION.md` for the plan and the
//! hand-off notes.
//!
//! Unlike DLSS Ray Reconstruction, which takes the finished noisy frame and upscales it,
//! Ray Regeneration denoises each ray-traced signal on its own, at render size, before
//! the title composites it: for the title's reflections that is the indirect specular
//! signal (radiance in RGB, ray hit distance in A). The title's own reflection filters are
//! the ones [`crate::rr`] already turns off (`larp_game::KnownBuild::denoiser_filters` and
//! `denoiser_histories`).
//!
//! AMD's requirements (`denoising.md`, "Requirements"): a Radeon RX 9000 series card,
//! D3D12 with SM 6.6, Windows 11 (Proton reports Windows 11 to vodka.exe, see
//! `vodka-linux/run.sh`). On other cards `ffxCreateContext` refuses and nothing changes.
//!
//! Phase 1 (this file): load the library, the API's structures (layouts checked against
//! the SDK's C headers with clang, see the tests), and a probe at startup that says
//! whether a context can be made on this card. `LARP_FSR_RAYREGEN=probe` runs it.
//!
//! Phase 3a (`LARP_FSR_RAYREGEN=1`): the probe, and at the title's reflection spatial filter
//! a log line of what a dispatch there would take (the filter's bindings, the FSR inputs,
//! the camera, the G-buffer). Nothing is recorded yet.
//!
//! Phase 3b (`LARP_FSR_RAYREGEN=2`): the title's half-size reflections denoised before its
//! spatial filter reads them ([`denoise`]).

use std::ffi::c_void;
use std::sync::OnceLock;

use windows::core::Interface;

use crate::ffx::{self, Header, Resource};

/// `FFX_API_EFFECT_ID_DENOISER`.
const EFFECT: u64 = 0x0005_0000;
/// `FFX_API_CREATE_CONTEXT_DESC_TYPE_DENOISER`.
pub const CREATE_DENOISER: u64 = EFFECT | 0x01;
/// `FFX_API_CONFIGURE_DESC_TYPE_DENOISER_KEYVALUE`.
pub const CONFIGURE_DENOISER_KEYVALUE: u64 = EFFECT | 0x21;
/// `FFX_API_DISPATCH_DESC_TYPE_DENOISER`.
pub const DISPATCH_DENOISER: u64 = EFFECT | 0x41;
/// `FFX_API_DISPATCH_DESC_TYPE_DENOISER_INDIRECT_SPECULAR`.
pub const DISPATCH_DENOISER_INDIRECT_SPECULAR: u64 = EFFECT | 0x48;
/// `FFX_API_QUERY_DESC_TYPE_DENOISER_GPU_MEMORY_USAGE`.
pub const QUERY_DENOISER_GPU_MEMORY: u64 = EFFECT | 0x82;

/// `FFX_DENOISER_VERSION` the structures below follow (1.2.1).
pub const API_VERSION: u32 = (1 << 22) | (2 << 12) | 1;

/// `FfxApiDenoiserSignalFlags`.
pub mod signal {
    pub const AMBIENT_OCCLUSION: u32 = 1 << 0;
    pub const DIRECT_DIFFUSE: u32 = 1 << 1;
    pub const DIRECT_SPECULAR: u32 = 1 << 2;
    pub const DOMINANT_LIGHT_VISIBILITY: u32 = 1 << 3;
    pub const INDIRECT_DIFFUSE: u32 = 1 << 4;
    pub const INDIRECT_SPECULAR: u32 = 1 << 5;
    pub const SPECULAR_OCCLUSION: u32 = 1 << 6;
}

/// `FfxApiDispatchDenoiserFlags`.
pub mod dispatch_flags {
    /// History is dropped (camera cut).
    pub const RESET: u32 = 1 << 0;
    /// Albedo is given as is, not as its square root.
    pub const NON_ENCODED_ALBEDO: u32 = 1 << 1;
}

/// `ffxCreateContextDescDenoiser` (40 bytes).
#[repr(C)]
pub struct CreateDenoiser {
    pub header: Header,
    pub version: u32,
    pub max_render: [u32; 2],
    pub signal_flags: u32,
    pub checkerboard_signal_flags: u32,
    pub flags: u32,
}

/// `FfxApiDenoiserSignal` (104 bytes).
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Signal {
    pub input: Resource,
    pub output: Resource,
    pub checkerboard_origin: u32,
}

/// `ffxDispatchDescDenoiser` (448 bytes): the guides shared by every signal.
#[repr(C)]
pub struct DispatchDenoiser {
    pub header: Header,
    pub command_list: *mut c_void,
    /// R: signed linear depth.
    pub linear_depth: Resource,
    /// RG: previous UV - current UV; B: previous linear depth - current.
    pub motion_vectors: Resource,
    /// RG: octahedral normal; B: linear roughness; A: material type (0-3).
    pub normals: Resource,
    /// RGB: sqrt(specular albedo), unless `NON_ENCODED_ALBEDO`.
    pub specular_albedo: Resource,
    /// RGB: sqrt(diffuse albedo), unless `NON_ENCODED_ALBEDO`.
    pub diffuse_albedo: Resource,
    pub motion_vector_scale: [f32; 3],
    /// Pixels.
    pub jitter: [f32; 2],
    /// Previous camera position - current, world space.
    pub camera_position_delta: [f32; 3],
    /// World to view, row-major, row vectors.
    pub view: [f32; 16],
    /// View to projection, unjittered, row-major, row vectors.
    pub projection: [f32; 16],
    /// Linear depth bounds (min, max); outside them the signal passes through.
    pub linear_depth_bounds: [f32; 2],
    pub render_size: [u32; 2],
    /// Previous + 1 in normal play; anything else resets history.
    pub frame_index: u32,
    pub flags: u32,
}

/// `ffxDispatchDescDenoiserIndirectSpecular` (120 bytes), chained after [`DispatchDenoiser`].
/// RGB: indirect specular radiance; A: its ray hit distance.
#[repr(C)]
pub struct DispatchIndirectSpecular {
    pub header: Header,
    pub signal: Signal,
}

/// `FfxApiEffectMemoryUsage`.
#[repr(C)]
#[derive(Default, Clone, Copy)]
pub struct MemoryUsage {
    pub total: u64,
    pub aliasable: u64,
}

/// `ffxQueryDescDenoiserGetGPUMemoryUsage` (56 bytes).
#[repr(C)]
struct QueryMemory {
    header: Header,
    device: *mut c_void,
    max_render: [u32; 2],
    signal_flags: u32,
    checkerboard_signal_flags: u32,
    flags: u32,
    usage: *mut MemoryUsage,
}

const _: () = {
    use std::mem::{offset_of, size_of};
    assert!(size_of::<Resource>() == 48);
    assert!(size_of::<CreateDenoiser>() == 40);
    assert!(offset_of!(CreateDenoiser, version) == 16);
    assert!(offset_of!(CreateDenoiser, max_render) == 20);
    assert!(offset_of!(CreateDenoiser, signal_flags) == 28);
    assert!(offset_of!(CreateDenoiser, flags) == 36);
    assert!(size_of::<Signal>() == 104);
    assert!(offset_of!(Signal, output) == 48);
    assert!(offset_of!(Signal, checkerboard_origin) == 96);
    assert!(size_of::<DispatchDenoiser>() == 448);
    assert!(offset_of!(DispatchDenoiser, command_list) == 16);
    assert!(offset_of!(DispatchDenoiser, linear_depth) == 24);
    assert!(offset_of!(DispatchDenoiser, motion_vectors) == 72);
    assert!(offset_of!(DispatchDenoiser, normals) == 120);
    assert!(offset_of!(DispatchDenoiser, specular_albedo) == 168);
    assert!(offset_of!(DispatchDenoiser, diffuse_albedo) == 216);
    assert!(offset_of!(DispatchDenoiser, motion_vector_scale) == 264);
    assert!(offset_of!(DispatchDenoiser, jitter) == 276);
    assert!(offset_of!(DispatchDenoiser, camera_position_delta) == 284);
    assert!(offset_of!(DispatchDenoiser, view) == 296);
    assert!(offset_of!(DispatchDenoiser, projection) == 360);
    assert!(offset_of!(DispatchDenoiser, linear_depth_bounds) == 424);
    assert!(offset_of!(DispatchDenoiser, render_size) == 432);
    assert!(offset_of!(DispatchDenoiser, frame_index) == 440);
    assert!(offset_of!(DispatchDenoiser, flags) == 444);
    assert!(size_of::<DispatchIndirectSpecular>() == 120);
    assert!(size_of::<QueryMemory>() == 56);
    assert!(offset_of!(QueryMemory, max_render) == 24);
    assert!(offset_of!(QueryMemory, usage) == 48);
};

/// What `LARP_FSR_RAYREGEN` asks for.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    Off,
    /// Make a context once at startup, say what happened, and destroy it.
    Probe,
    /// The probe, and (phase 3a) gather what a dispatch needs at the title's reflection
    /// spatial filter, saying what was found. The picture does not change yet.
    Gather,
    /// Gather, and (phase 3b) denoise the title's half-size reflections before its
    /// spatial filter reads them.
    Denoise,
}

pub fn mode() -> Mode {
    static MODE: OnceLock<Mode> = OnceLock::new();
    *MODE.get_or_init(|| match std::env::var("LARP_FSR_RAYREGEN").ok().as_deref().map(str::trim) {
        Some("probe") => Mode::Probe,
        Some("1" | "on" | "gather") => Mode::Gather,
        Some("2" | "denoise") => Mode::Denoise,
        _ => Mode::Off,
    })
}

/// The signals this port denoises: the title's reflections.
const SIGNALS: u32 = signal::INDIRECT_SPECULAR;

/// Once, after the first FSR context is made: whether this card and runtime make a Ray
/// Regeneration context at `max_render`. Logs one line either way; changes nothing.
pub fn probe(max_render: [u32; 2]) {
    static DONE: OnceLock<()> = OnceLock::new();
    if mode() == Mode::Off || DONE.set(()).is_err() {
        return;
    }
    let versions: Vec<String> = ffx::versions(CREATE_DENOISER).into_iter().map(|(_, n)| n).collect();
    let (Some(api), Some(mut backend), Some(host)) = (ffx::api(), ffx::backend(), crate::host::host()) else {
        tracing::warn!("FSR Ray Regeneration probe: no FidelityFX runtime or host device");
        return;
    };
    let mut usage = MemoryUsage::default();
    let mut q = QueryMemory {
        header: Header::new(QUERY_DENOISER_GPU_MEMORY),
        device: host.device.as_raw(),
        max_render,
        signal_flags: SIGNALS,
        checkerboard_signal_flags: 0,
        flags: 0,
        usage: &mut usage,
    };
    // SAFETY: the runtime's query with no context; it writes `usage`, alive for the call.
    let memory_result = unsafe { (api.query)(std::ptr::null_mut(), &mut q.header) };
    let mut create = CreateDenoiser {
        header: Header { kind: CREATE_DENOISER, next: &mut backend.header },
        version: API_VERSION,
        max_render,
        signal_flags: SIGNALS,
        checkerboard_signal_flags: 0,
        flags: 0,
    };
    let mut context: ffx::Context = std::ptr::null_mut();
    // SAFETY: the runtime's call with a chain of our descriptions, alive for the call.
    let result = unsafe { (api.create)(&mut context, &mut create.header, std::ptr::null()) };
    let made = result == ffx::OK && !context.is_null();
    let runs = if made { ffx::provider(&mut context) } else { None };
    if made {
        // SAFETY: the context just made, destroyed once.
        unsafe { (api.destroy)(&mut context, std::ptr::null()) };
    }
    let versions = if versions.is_empty() { "none".to_owned() } else { versions.join(", ") };
    if made {
        tracing::info!(
            versions,
            runs = runs.as_deref().unwrap_or("?"),
            max_render = format_args!("{}x{}", max_render[0], max_render[1]),
            memory_mb = if memory_result == ffx::OK { usage.total / (1 << 20) } else { 0 },
            "FSR Ray Regeneration probe: a denoiser context (indirect specular) was made and destroyed; this card can run it"
        );
    } else {
        tracing::warn!(
            versions,
            result,
            max_render = format_args!("{}x{}", max_render[0], max_render[1]),
            "FSR Ray Regeneration probe: the runtime refused a denoiser context (it needs an RX 9000 card, Windows 11 \
             reported, and amd_fidelityfx_denoiser_dx12.dll in LARP_FSR_PATH)"
        );
    }
}

// Phase 3a: gathering. What a denoiser dispatch at the title's reflection spatial filter
// (`SpatialFilter_Std`, `63381c3250b287fa`) would take, collected from three places in the
// frame, and said in the log. Nothing is recorded; the picture does not change.

/// Whether phase 3a's gathering runs (`LARP_FSR_RAYREGEN=1`).
pub(crate) fn gathering() -> bool {
    matches!(mode(), Mode::Gather | Mode::Denoise)
}

/// Whether phase 3b's denoising runs (`LARP_FSR_RAYREGEN=2`, and not turned off by
/// [`toggle`]).
pub(crate) fn denoising() -> bool {
    mode() == Mode::Denoise && !OFF.load(std::sync::atomic::Ordering::Relaxed)
}

/// Turned off by the comparison key ([`toggle`]).
static OFF: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Whether the comparison key ([`toggle`]) is taken: while `LARP_FSR_RAYREGEN=2`.
pub fn denoise_toggles() -> bool {
    mode() == Mode::Denoise
}

/// The comparison key (F11, diagnostics builds): denoising off, or on again (its history
/// starts over).
pub fn toggle() {
    let off = !OFF.fetch_xor(true, std::sync::atomic::Ordering::Relaxed);
    tracing::info!(on = !off, "FSR Ray Regeneration: denoising turned {} (F11)", if off { "off" } else { "on" });
}

/// The title's reflection spatial filter: its program hash and the table-1 entries it binds
/// (dword offsets), as found in a capture (`docs/RAY-REGENERATION.md`, phase 2 findings).
pub(crate) const SPATIAL_FILTER: &str = "63381c3250b287fa";
pub(crate) const SPATIAL_SLOTS: [(&str, u32); 9] = [
    ("radiance", 64),
    ("hit distance", 56),
    ("guide s1+16", 16),
    ("guide s1+24", 24),
    ("guide s1+32", 32),
    ("guide s1+40", 40),
    ("guide s1+48", 48),
    ("output s1+72", 72),
    ("output s1+80", 80),
];
/// The title's temporal resolve, whose constants hold the camera ([`crate::rr::note_view`]).
pub(crate) const TEMPORAL_RESOLVE: &str = "71883e40620a567a";

/// The upscaler's inputs as the title last gave them to FSR ([`note_upscale`]): depth,
/// motion vectors and the camera, the frame (`presented() + 1`) they came at.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Upscale {
    pub depth: usize,
    pub vectors: usize,
    pub render: [u32; 2],
    pub vectors_scale: [f32; 2],
    pub jitter: [f32; 2],
    pub planes: [f32; 2],
    pub fov: f32,
    pub depth_inverted: bool,
    pub frame: u64,
}

static UPSCALE: std::sync::Mutex<Option<Upscale>> = std::sync::Mutex::new(None);
static VIEW: std::sync::Mutex<Option<(crate::rr::View, u64)>> = std::sync::Mutex::new(None);

/// At the title's FSR dispatch.
pub(crate) fn note_upscale(u: Upscale) {
    if gathering() {
        *UPSCALE.lock().unwrap_or_else(|e| e.into_inner()) = Some(u);
    }
}

/// At the title's temporal resolve: its constants' words.
pub(crate) fn note_view(words: &[u32]) {
    // The G-buffer conversion borrowed from DLSS RR ([`crate::rr::gather_for_rrgen`]) uses the
    // camera for N.V.
    crate::rr::note_view(words);
    if let Some(view) = crate::rr::View::of_constants(words) {
        *VIEW.lock().unwrap_or_else(|e| e.into_inner()) = Some((view, crate::queue::presented() + 1));
    }
}

/// A title texture's size and format, from its host copy.
fn described(resource: usize) -> String {
    if resource == 0 {
        return "none".to_owned();
    }
    match crate::resource::host_side(resource as crate::object::This) {
        Some((host, _)) => {
            // SAFETY: a live resource.
            let d = unsafe { host.texture.GetDesc() };
            format!("{}x{} f{}", d.Width, d.Height, d.Format.0)
        }
        None => "no host copy".to_owned(),
    }
}

/// At the title's reflection spatial filter: what it binds (`found`, in [`SPATIAL_SLOTS`]
/// order) and what else a dispatch would need, said at its 1st, 120th and 1200th time.
pub(crate) fn at_spatial_filter(found: &[Option<usize>; SPATIAL_SLOTS.len()]) {
    use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
    static SEEN: AtomicU64 = AtomicU64::new(0);
    let n = SEEN.fetch_add(1, Relaxed) + 1;
    if ![1, 120, 1200].contains(&n) {
        return;
    }
    let frame = crate::queue::presented() + 1;
    let slots: Vec<String> = SPATIAL_SLOTS
        .iter()
        .zip(found)
        .map(|((name, _), r)| format!("{name}: {}", r.map_or_else(|| "unbound".to_owned(), described)))
        .collect();
    let upscale = *UPSCALE.lock().unwrap_or_else(|e| e.into_inner());
    let upscale = upscale.map_or_else(
        || "none yet".to_owned(),
        |u| {
            format!(
                "{} frame(s) old: depth {} ({}), vectors {}, render {}x{}, vectors scale {:?}, jitter {:?}, \
                 planes {:?}, fov {}, depth inverted {}",
                frame.saturating_sub(u.frame),
                described(u.depth),
                if u.depth_inverted { "inverted" } else { "not inverted" },
                described(u.vectors),
                u.render[0],
                u.render[1],
                u.vectors_scale,
                u.jitter,
                u.planes,
                u.fov,
                u.depth_inverted
            )
        },
    );
    let view = *VIEW.lock().unwrap_or_else(|e| e.into_inner());
    let view = view.map_or_else(
        || "none yet".to_owned(),
        |(v, at)| format!("{} frame(s) old, position {:?}, scale {:?}", frame.saturating_sub(at), v.position, v.scale),
    );
    let gbuffer = crate::rr::gbuffer::latest().map_or_else(
        || "none (G-buffer tracking found no pass matching the map)".to_owned(),
        |b| {
            let slots: Vec<String> = b.slots.iter().map(|&r| described(r)).collect();
            format!("{} frame(s) old, {}x{}, targets {slots:?}", frame.saturating_sub(b.frame), b.size[0], b.size[1])
        },
    );
    tracing::info!(
        time = n,
        frame,
        "FSR Ray Regeneration gather (phase 3a, the picture is unchanged): at the reflection spatial filter: {}; \
         FSR inputs: {upscale}; camera: {view}; G-buffer: {gbuffer}",
        slots.join(", ")
    );
}

// Phase 3b: denoising. At the title's reflection spatial filter, before it runs:
// 1. `pack`: the title's half-size reflection radiance (RGB) and hit distance (A) into one
//    texture, and the guides at that size from the full-size depth, motion vectors and the
//    G-buffer DLSS RR's conversion makes ([`crate::rr::gather_for_rrgen`]);
// 2. the denoiser (indirect specular) on them, at half size;
// 3. `write_back`: its output into the title's radiance texture, which the spatial filter
//    then reads as if the title had written it.
// The title's own spatial filter and temporal resolve still run after it (first try).

use windows::Win32::Graphics::Direct3D12::*;
use crate::host::HostList;
use windows::Win32::Graphics::Dxgi::Common::*;

const PASS_SOURCE: &str = r#"
#define RS "RootConstants(num32BitConstants=12, b0), DescriptorTable(SRV(t0, numDescriptors=7), UAV(u0, numDescriptors=6))"
cbuffer Constants : register(b0) {
    uint half_w;
    uint half_h;
    uint full_w;
    uint full_h;
    float near_plane;
    float far_plane;
    uint flags;
    uint pad0;
    float4 pad1;
};
Texture2D<float4> radiance_in : register(t0);
Texture2D<float> hit_in : register(t1);
Texture2D<float> depth_in : register(t2);
Texture2D<float2> vectors_in : register(t3);
Texture2D<float4> albedo_in : register(t4);
Texture2D<float4> specular_in : register(t5);
Texture2D<float4> normals_in : register(t6);
RWTexture2D<float4> signal_out : register(u0);
RWTexture2D<float> depth_out : register(u1);
RWTexture2D<float4> vectors_out : register(u2);
RWTexture2D<float4> normals_out : register(u3);
RWTexture2D<float4> specular_out : register(u4);
RWTexture2D<float4> diffuse_out : register(u5);

float2 octahedron(float3 n) {
    n.xy /= abs(n.x) + abs(n.y) + abs(n.z);
    float2 k = float2(n.x >= 0.0 ? 1.0 : -1.0, n.y >= 0.0 ? 1.0 : -1.0);
    if (n.z < 0.0) {
        n.xy = (1.0 - abs(n.yx)) * k;
    }
    return n.xy * 0.5 + 0.5;
}

float3 finite(float3 c) {
    return all(isfinite(c)) ? max(c, 0.0) : float3(0.0, 0.0, 0.0);
}

[RootSignature(RS)]
[numthreads(8, 8, 1)]
void pack(uint3 id : SV_DispatchThreadID) {
    if (id.x >= half_w || id.y >= half_h) {
        return;
    }
    // The full-size texel this half-size texel stands for: the top-left of its 2x2.
    uint2 full = min(id.xy * uint2(full_w, full_h) / uint2(half_w, half_h), uint2(full_w - 1, full_h - 1));
    float hit = hit_in[id.xy];
    signal_out[id.xy] = float4(finite(radiance_in[id.xy].rgb), isfinite(hit) ? max(hit, 0.0) : 0.0);
    // Reversed depth (1 at the near plane, 0 at the far one) to view-space z: the camera
    // looks down -z, so what it sees has negative z (AMD's "signed linear depth").
    float d = depth_in[full];
    float linear_depth = near_plane * far_plane / (d * (far_plane - near_plane) + near_plane);
    depth_out[id.xy] = -linear_depth;
    // The title's vectors are in pixels, current to previous: previous UV - current UV.
    vectors_out[id.xy] = float4(vectors_in[full] / float2(full_w, full_h), 0.0, 0.0);
    float4 n = normals_in[full];
    float3 normal = dot(n.xyz, n.xyz) > 1e-12 ? normalize(n.xyz) : float3(0.0, 0.0, 1.0);
    normals_out[id.xy] = float4(octahedron(normal), saturate(n.w), 0.0);
    specular_out[id.xy] = float4(sqrt(saturate(specular_in[full].rgb)), 1.0);
    diffuse_out[id.xy] = float4(sqrt(saturate(albedo_in[full].rgb)), 1.0);
}

[RootSignature(RS)]
[numthreads(8, 8, 1)]
void write_back(uint3 id : SV_DispatchThreadID) {
    if (id.x >= half_w || id.y >= half_h) {
        return;
    }
    // radiance_in (t0) is the denoiser's output here; signal_out (u0) the title's radiance.
    signal_out[id.xy] = float4(finite(radiance_in[id.xy].rgb), 1.0);
}
"#;

const GROUP: u32 = 8;
/// The views of one pass: seven inputs, six outputs.
const VIEWS: usize = 13;
/// Slots of views in the heap; each frame takes two (pack, write back). A slot is free again
/// once the list that named it has run ([`HostList::hold`] of its token).
const SLOTS: usize = 32;

struct Passes {
    root: ID3D12RootSignature,
    pack: ID3D12PipelineState,
    write_back: ID3D12PipelineState,
}
// SAFETY: D3D12 objects are free-threaded.
unsafe impl Send for Passes {}
unsafe impl Sync for Passes {}

fn passes(device: &ID3D12Device) -> Result<&'static Passes, String> {
    static PASSES: OnceLock<Result<Passes, String>> = OnceLock::new();
    PASSES
        .get_or_init(|| {
            let compile = |entry: windows::core::PCSTR| {
                crate::host::compile(PASS_SOURCE, entry, windows::core::s!("cs_5_1"))
                    .map_err(|e| format!("HLSL compile: {e}"))
            };
            let pack = compile(windows::core::s!("pack"))?;
            let write_back = compile(windows::core::s!("write_back"))?;
            // SAFETY: compiled blobs that carry `[RootSignature(RS)]`.
            unsafe {
                let root: ID3D12RootSignature =
                    device.CreateRootSignature(0, &pack).map_err(|e| format!("CreateRootSignature: {e}"))?;
                let pso = |code: &[u8]| -> Result<ID3D12PipelineState, String> {
                    device
                        .CreateComputePipelineState(&D3D12_COMPUTE_PIPELINE_STATE_DESC {
                            pRootSignature: std::mem::transmute_copy(&root),
                            CS: D3D12_SHADER_BYTECODE { pShaderBytecode: code.as_ptr().cast(), BytecodeLength: code.len() },
                            ..Default::default()
                        })
                        .map_err(|e| format!("CreateComputePipelineState: {e}"))
                };
                Ok(Passes { pack: pso(&pack)?, write_back: pso(&write_back)?, root })
            }
        })
        .as_ref()
        .map_err(Clone::clone)
}

/// The textures of one half size: the denoiser's input and output, and its five guides.
struct Owned {
    size: [u32; 2],
    signal: ID3D12Resource,
    denoised: ID3D12Resource,
    depth: ID3D12Resource,
    vectors: ID3D12Resource,
    normals: ID3D12Resource,
    specular: ID3D12Resource,
    diffuse: ID3D12Resource,
}

impl Owned {
    /// The pack's outputs, in the order of `u0..u5`.
    fn packed(&self) -> [&ID3D12Resource; 6] {
        [&self.signal, &self.depth, &self.vectors, &self.normals, &self.specular, &self.diffuse]
    }
}

const RGBA16F: DXGI_FORMAT = DXGI_FORMAT_R16G16B16A16_FLOAT;

fn texture(device: &ID3D12Device, size: [u32; 2], format: DXGI_FORMAT) -> Result<ID3D12Resource, String> {
    let heap = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() };
    let mut made: Option<ID3D12Resource> = None;
    // SAFETY: a committed texture made in the shader-resource state.
    unsafe {
        device
            .CreateCommittedResource(
                &heap,
                D3D12_HEAP_FLAG_NONE,
                &D3D12_RESOURCE_DESC {
                    Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
                    Width: u64::from(size[0]),
                    Height: size[1],
                    DepthOrArraySize: 1,
                    MipLevels: 1,
                    Format: format,
                    SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                    Flags: D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
                    ..Default::default()
                },
                D3D12_RESOURCE_STATE_ALL_SHADER_RESOURCE,
                None,
                &mut made,
            )
            .map_err(|e| format!("CreateCommittedResource {}x{} f{}: {e}", size[0], size[1], format.0))?;
    }
    made.ok_or_else(|| "CreateCommittedResource gave nothing".to_owned())
}

fn owned(device: &ID3D12Device, size: [u32; 2]) -> Result<Owned, String> {
    Ok(Owned {
        size,
        signal: texture(device, size, RGBA16F)?,
        denoised: texture(device, size, RGBA16F)?,
        depth: texture(device, size, DXGI_FORMAT_R32_FLOAT)?,
        vectors: texture(device, size, RGBA16F)?,
        normals: texture(device, size, RGBA16F)?,
        specular: texture(device, size, RGBA16F)?,
        diffuse: texture(device, size, RGBA16F)?,
    })
}

/// A denoiser context, destroyed when the last list that ran it lets it go.
struct Denoiser {
    context: std::sync::Mutex<ffx::Context>,
    size: [u32; 2],
}
// SAFETY: the runtime's context is used under its lock only.
unsafe impl Send for Denoiser {}
unsafe impl Sync for Denoiser {}

impl Drop for Denoiser {
    fn drop(&mut self) {
        if let Some(api) = ffx::api() {
            let context = self.context.get_mut().unwrap_or_else(|e| e.into_inner());
            // SAFETY: our context, destroyed once, no list left to run it.
            unsafe { (api.destroy)(context, std::ptr::null()) };
        }
    }
}

fn make_denoiser(size: [u32; 2]) -> Result<Denoiser, String> {
    let (Some(api), Some(mut backend)) = (ffx::api(), ffx::backend()) else {
        return Err("no FidelityFX runtime".to_owned());
    };
    let mut create = CreateDenoiser {
        header: Header { kind: CREATE_DENOISER, next: &mut backend.header },
        version: API_VERSION,
        max_render: size,
        signal_flags: SIGNALS,
        checkerboard_signal_flags: 0,
        flags: 0,
    };
    let mut context: ffx::Context = std::ptr::null_mut();
    // SAFETY: the runtime's call with a chain of our descriptions, alive for the call.
    let result = unsafe { (api.create)(&mut context, &mut create.header, std::ptr::null()) };
    if result != ffx::OK || context.is_null() {
        return Err(format!("ffxCreateContext refused ({result})"));
    }
    configure_keys(api, &mut context);
    Ok(Denoiser { context: std::sync::Mutex::new(context), size })
}

/// `ffxConfigureDescDenoiserKeyValue`.
#[repr(C)]
struct ConfigureKeyValue {
    header: Header,
    key: u64,
    count: u64,
    data: *const c_void,
}

/// `FfxApiConfigureDenoiserKey`'s float settings, by the names `LARP_RRGEN_KEYS` uses.
const KEYS: [(&str, u64); 6] = [
    ("normal_strength", 1),
    ("stability_bias", 2),
    ("max_radiance", 3),
    ("clip_k", 4),
    ("kernel_relaxation", 5),
    ("disocclusion", 6),
];

/// Overrides the denoiser's settings from `LARP_RRGEN_KEYS`, a comma-separated list of
/// `name=value` (names in [`KEYS`]), e.g. `max_radiance=16,clip_k=3`.
fn configure_keys(api: &ffx::Api, context: &mut ffx::Context) {
    // The runtime's defaults (`FFX_API_QUERY_DESC_TYPE_DENOISER_GET_DEFAULT_KEYVALUE`), logged.
    let mut defaults = Vec::new();
    for &(name, key) in &KEYS {
        let mut value = f32::NAN;
        let mut query = ConfigureKeyValue {
            header: Header { kind: EFFECT | 0x81, next: std::ptr::null_mut() },
            key,
            count: 1,
            data: (&raw mut value).cast_const().cast(),
        };
        // SAFETY: a live context; the description and the value it is written to outlive the call.
        let result = unsafe { (api.query)(context, &mut query.header) };
        defaults.push(format!("{name}={value} ({result})"));
    }
    tracing::info!(defaults = defaults.join(", "), "FSR Ray Regeneration: denoiser settings' defaults");
    let Ok(list) = std::env::var("LARP_RRGEN_KEYS") else { return };
    for item in list.split(',').map(str::trim).filter(|i| !i.is_empty()) {
        let parsed = item.split_once('=').and_then(|(name, value)| {
            let key = KEYS.iter().find(|k| k.0 == name.trim())?.1;
            Some((key, value.trim().parse::<f32>().ok()?))
        });
        let Some((key, value)) = parsed else {
            tracing::warn!(item, "FSR Ray Regeneration: LARP_RRGEN_KEYS item not understood");
            continue;
        };
        let configure = ConfigureKeyValue {
            header: Header { kind: CONFIGURE_DENOISER_KEYVALUE, next: std::ptr::null_mut() },
            key,
            count: 1,
            data: (&raw const value).cast(),
        };
        // SAFETY: a live context; the description and its value outlive the call.
        let result = unsafe { (api.configure)(context, &configure.header) };
        tracing::info!(item, result, "FSR Ray Regeneration: denoiser setting overridden");
    }
}

/// What the denoising keeps between frames.
struct Kept {
    owned: Option<Owned>,
    denoiser: Option<std::sync::Arc<Denoiser>>,
    heap: Option<ID3D12DescriptorHeap>,
    tokens: Vec<std::sync::Arc<()>>,
    next_slot: usize,
    frame_index: u32,
    last_frame: u64,
    last_position: Option<[f32; 3]>,
    failed: bool,
}
// SAFETY: D3D12 objects are free-threaded; reached under `KEPT`'s lock.
unsafe impl Send for Kept {}

static KEPT: std::sync::Mutex<Kept> = std::sync::Mutex::new(Kept {
    owned: None,
    denoiser: None,
    heap: None,
    tokens: Vec::new(),
    next_slot: 0,
    frame_index: 0,
    last_frame: 0,
    last_position: None,
    failed: false,
});

static DENOISED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static SKIPPED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Says once per distinct reason why a frame was not denoised.
fn skipped(why: &str) -> bool {
    use std::sync::atomic::Ordering::Relaxed;
    SKIPPED.fetch_add(1, Relaxed);
    static LAST: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    if *last != why {
        tracing::warn!(
            denoised = DENOISED.load(Relaxed),
            skipped = SKIPPED.load(Relaxed),
            "FSR Ray Regeneration: this frame's reflections not denoised: {why}"
        );
        why.clone_into(&mut last);
    }
    false
}

/// A free slot of the views heap (made at first use), held by `list` until it has run.
fn slot(kept: &mut Kept, device: &ID3D12Device, list: &HostList) -> Result<(ID3D12DescriptorHeap, usize), String> {
    if kept.heap.is_none() {
        // SAFETY: plain creation of a shader-visible heap.
        let heap: ID3D12DescriptorHeap = unsafe {
            device.CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                Type: D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV,
                NumDescriptors: (VIEWS * SLOTS) as u32,
                Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
                ..Default::default()
            })
        }
        .map_err(|e| format!("CreateDescriptorHeap: {e}"))?;
        kept.heap = Some(heap);
        kept.tokens = (0..SLOTS).map(|_| std::sync::Arc::new(())).collect();
    }
    let free = (0..SLOTS)
        .map(|i| (kept.next_slot + i) % SLOTS)
        .find(|&s| std::sync::Arc::strong_count(&kept.tokens[s]) == 1)
        .ok_or_else(|| "every view slot is held by a list not yet run".to_owned())?;
    // The list's release of the token (after its run) before our writes to the slot.
    std::sync::atomic::fence(std::sync::atomic::Ordering::Acquire);
    kept.next_slot = (free + 1) % SLOTS;
    list.hold(Box::new(kept.tokens[free].clone()));
    Ok((kept.heap.clone().expect("made above"), free))
}

/// Writes a pass's views into `slot`: SRVs of `inputs` (t0..t6, `None` a null view) with
/// their formats, UAVs of `outputs` (u0..u5). Returns the slot's start for the root table.
fn views(
    device: &ID3D12Device,
    heap: &ID3D12DescriptorHeap,
    slot: usize,
    inputs: &[Option<(&ID3D12Resource, DXGI_FORMAT)>; 7],
    outputs: &[Option<(&ID3D12Resource, DXGI_FORMAT)>; 6],
) -> D3D12_GPU_DESCRIPTOR_HANDLE {
    // SAFETY: views of live resources into a slot no list on the card names.
    unsafe {
        let step = device.GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV) as usize;
        let offset = slot * VIEWS * step;
        let start = heap.GetCPUDescriptorHandleForHeapStart().ptr + offset;
        let at = |i: usize| D3D12_CPU_DESCRIPTOR_HANDLE { ptr: start + i * step };
        for (i, input) in inputs.iter().enumerate() {
            let format = input.map_or(DXGI_FORMAT_R32_FLOAT, |(_, f)| f);
            let desc = D3D12_SHADER_RESOURCE_VIEW_DESC {
                Format: format,
                ViewDimension: D3D12_SRV_DIMENSION_TEXTURE2D,
                Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
                Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 { Texture2D: D3D12_TEX2D_SRV { MipLevels: 1, ..Default::default() } },
            };
            device.CreateShaderResourceView(input.map(|(r, _)| r), Some(&desc), at(i));
        }
        for (i, output) in outputs.iter().enumerate() {
            let format = output.map_or(RGBA16F, |(_, f)| f);
            let desc = D3D12_UNORDERED_ACCESS_VIEW_DESC {
                Format: format,
                ViewDimension: D3D12_UAV_DIMENSION_TEXTURE2D,
                Anonymous: D3D12_UNORDERED_ACCESS_VIEW_DESC_0 { Texture2D: D3D12_TEX2D_UAV::default() },
            };
            device.CreateUnorderedAccessView(output.map(|(r, _)| r), None, Some(&desc), at(7 + i));
        }
        D3D12_GPU_DESCRIPTOR_HANDLE { ptr: heap.GetGPUDescriptorHandleForHeapStart().ptr + offset as u64 }
    }
}

/// The SRV format of a depth texture's depth plane.
fn depth_view_format(format: DXGI_FORMAT) -> DXGI_FORMAT {
    match format {
        DXGI_FORMAT_D32_FLOAT_S8X24_UINT | DXGI_FORMAT_R32G8X24_TYPELESS => DXGI_FORMAT_R32_FLOAT_X8X24_TYPELESS,
        DXGI_FORMAT_D32_FLOAT | DXGI_FORMAT_R32_TYPELESS => DXGI_FORMAT_R32_FLOAT,
        DXGI_FORMAT_D24_UNORM_S8_UINT | DXGI_FORMAT_R24G8_TYPELESS => DXGI_FORMAT_R24_UNORM_X8_TYPELESS,
        DXGI_FORMAT_D16_UNORM | DXGI_FORMAT_R16_TYPELESS => DXGI_FORMAT_R16_UNORM,
        other => other,
    }
}

/// World to view and the unjittered projection, row-major with row vectors, from the title's
/// camera (`view_to_world` rows: right, up, back; the camera looks down -z) and reversed depth.
fn matrices(view: &crate::rr::View, position: [f32; 3], near: f32, far: f32) -> ([f32; 16], [f32; 16]) {
    let [right, up, back] = [0, 1, 2].map(|i| [view.view_to_world[i][0], view.view_to_world[i][1], view.view_to_world[i][2]]);
    let dot = |a: [f32; 3], b: [f32; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let world_to_view = [
        right[0], up[0], back[0], 0.0, //
        right[1], up[1], back[1], 0.0, //
        right[2], up[2], back[2], 0.0, //
        -dot(position, right), -dot(position, up), -dot(position, back), 1.0,
    ];
    // Reversed depth: z/w = 1 at -near, 0 at -far.
    let a = near / (far - near);
    let b = near * far / (far - near);
    let projection = [
        view.scale[0], 0.0, 0.0, 0.0, //
        0.0, view.scale[1], 0.0, 0.0, //
        0.0, 0.0, a, -1.0, //
        0.0, 0.0, b, 0.0,
    ];
    (world_to_view, projection)
}

/// At the title's reflection spatial filter, before its dispatch is recorded (`found` in
/// [`SPATIAL_SLOTS`] order): denoise the reflections into the radiance texture it reads.
/// Whether anything was recorded (the caller then sets the title's state again).
pub(crate) fn denoise(list: &HostList, found: &[Option<usize>; SPATIAL_SLOTS.len()]) -> bool {
    use std::sync::atomic::Ordering::Relaxed;
    let frame = crate::queue::presented() + 1;
    #[cfg(feature = "diagnostics")]
    write_pending(frame);
    let mut kept = KEPT.lock().unwrap_or_else(|e| e.into_inner());
    if kept.failed {
        return false;
    }
    // Once a frame: a second spatial filter in one frame (another view) keeps the title's.
    if kept.last_frame == frame {
        return false;
    }
    let (Some(api), Some(host)) = (ffx::api(), crate::host::host()) else {
        return skipped("no FidelityFX runtime or host device");
    };
    let (Some(radiance), Some(hit)) = (found[0], found[1]) else {
        return skipped("the spatial filter binds no radiance or hit distance");
    };
    let Some(upscale) = *UPSCALE.lock().unwrap_or_else(|e| e.into_inner()) else {
        return skipped("no FSR dispatch seen yet (depth, motion vectors, camera planes)");
    };
    if frame.saturating_sub(upscale.frame) > 2 {
        return skipped("the last FSR dispatch is more than 2 frames old");
    }
    let Some((view, view_frame)) = *VIEW.lock().unwrap_or_else(|e| e.into_inner()) else {
        return skipped("no camera yet");
    };
    if frame.saturating_sub(view_frame) > 2 || view.scale[0] <= 0.0 || view.scale[1] <= 0.0 {
        return skipped("the camera is more than 2 frames old, or has no projection scale");
    }
    // The title's textures, pinned until recorded.
    let mut held = Vec::new();
    let mut pin = |resource: usize, write: bool| -> Option<ID3D12Resource> {
        let pinned = crate::resource::held_texture(resource)?;
        let this = pinned.get();
        held.push(pinned);
        let tex = if write { crate::dlss::output_resource(list, this) } else { crate::dlss::input_resource(list, this) }?;
        list.keep(tex);
        Some(tex.clone())
    };
    let (Some(radiance), Some(hit), Some(depth), Some(vectors)) =
        (pin(radiance, true), pin(hit, false), pin(upscale.depth, false), pin(upscale.vectors, false))
    else {
        return skipped("a title texture (radiance, hit distance, depth, motion vectors) has no host copy");
    };
    let full = upscale.render;
    let Some(guides) = crate::rr::gather_for_rrgen(list, full) else {
        return skipped("no G-buffer guides at the render size (see the Ray Reconstruction line)");
    };
    if !guides.converted {
        return skipped("the G-buffer guides are not converted (normals and roughness apart)");
    }
    // SAFETY: live resources.
    let (radiance_desc, depth_desc, vectors_desc) = unsafe { (radiance.GetDesc(), depth.GetDesc(), vectors.GetDesc()) };
    let size = [radiance_desc.Width as u32, radiance_desc.Height];
    if size[0] == 0 || size[1] == 0 || size[0] > full[0] || size[1] > full[1] {
        return skipped("the radiance is not at most the render size");
    }
    let passes = match passes(&host.device) {
        Ok(p) => p,
        Err(why) => {
            kept.failed = true;
            tracing::warn!("FSR Ray Regeneration: the passes failed to build, denoising off: {why}");
            return false;
        }
    };
    if kept.owned.as_ref().is_none_or(|o| o.size != size) {
        kept.owned = None;
        match owned(&host.device, size) {
            Ok(o) => {
                tracing::info!(size = ?size, "FSR Ray Regeneration: half-size signal and guide textures made");
                kept.owned = Some(o);
            }
            Err(why) => return skipped(&why),
        }
    }
    if kept.denoiser.as_ref().is_none_or(|d| d.size != size) {
        kept.denoiser = None;
        match make_denoiser(size) {
            Ok(d) => {
                tracing::info!(size = ?size, "FSR Ray Regeneration: denoiser context made (indirect specular)");
                kept.denoiser = Some(std::sync::Arc::new(d));
            }
            Err(why) => {
                kept.failed = true;
                tracing::warn!("FSR Ray Regeneration: no denoiser context, denoising off: {why}");
                return false;
            }
        }
    }
    let (pack_heap, pack_slot) = match slot(&mut kept, &host.device, list) {
        Ok(s) => s,
        Err(why) => return skipped(&why),
    };
    let (back_heap, back_slot) = match slot(&mut kept, &host.device, list) {
        Ok(s) => s,
        Err(why) => return skipped(&why),
    };
    // History: frame index previous + 1 unless frames were missed, else a reset.
    let reset = kept.last_frame + 1 != frame;
    kept.frame_index = kept.frame_index.wrapping_add(1);
    kept.last_frame = frame;
    let delta = kept.last_position.map_or([0.0; 3], |p| [p[0] - view.position[0], p[1] - view.position[1], p[2] - view.position[2]]);
    kept.last_position = Some(view.position);
    let owned = kept.owned.as_ref().expect("made above");
    let denoiser = kept.denoiser.clone().expect("made above");
    let (near, far) = (upscale.planes[0].min(upscale.planes[1]), upscale.planes[0].max(upscale.planes[1]));

    let device = &host.device;
    let l = &list.list;
    let pack_table = views(
        device,
        &pack_heap,
        pack_slot,
        &[
            Some((&radiance, DXGI_FORMAT_R11G11B10_FLOAT)),
            Some((&hit, DXGI_FORMAT_R32_FLOAT)),
            Some((&depth, depth_view_format(depth_desc.Format))),
            Some((&vectors, if vectors_desc.Format == DXGI_FORMAT_R16G16_TYPELESS { DXGI_FORMAT_R16G16_FLOAT } else { vectors_desc.Format })),
            Some((&guides.albedo, RGBA16F)),
            Some((&guides.specular, RGBA16F)),
            Some((&guides.normals, RGBA16F)),
        ],
        &[
            Some((&owned.signal, RGBA16F)),
            Some((&owned.depth, DXGI_FORMAT_R32_FLOAT)),
            Some((&owned.vectors, RGBA16F)),
            Some((&owned.normals, RGBA16F)),
            Some((&owned.specular, RGBA16F)),
            Some((&owned.diffuse, RGBA16F)),
        ],
    );
    let back_table = views(
        device,
        &back_heap,
        back_slot,
        &[Some((&owned.denoised, RGBA16F)), None, None, None, None, None, None],
        &[Some((&radiance, DXGI_FORMAT_R11G11B10_FLOAT)), None, None, None, None, None],
    );
    for t in owned.packed().into_iter().chain([&owned.denoised]) {
        list.keep(t);
    }
    list.keep(&pack_heap);
    list.keep(&back_heap);
    let constants: [u32; 12] =
        [size[0], size[1], full[0], full[1], near.to_bits(), far.to_bits(), 0, 0, 0, 0, 0, 0];
    let groups = [size[0].div_ceil(GROUP), size[1].div_ceil(GROUP)];

    #[cfg(feature = "diagnostics")]
    let mut dump = (dump_asked() && PENDING.lock().unwrap_or_else(|e| e.into_inner()).is_none()).then(Vec::new);
    #[cfg(feature = "diagnostics")]
    if let Some(copies) = dump.as_mut() {
        copy_out(device, l, &[("radiance-in", &radiance), ("hit", &hit)], copies);
    }

    // 1. Pack.
    let around: Vec<[crate::barriers::Texture; 2]> = owned.packed().iter().map(|t| crate::barriers::srv_to_uav_around(t)).collect();
    list.note_gpu_work();
    crate::barriers::record_textures(l, &around.iter().map(|a| a[0]).collect::<Vec<_>>());
    // SAFETY: an open list, our heap, root signature and pipelines.
    unsafe {
        l.SetDescriptorHeaps(&[Some(pack_heap.clone())]);
        l.SetComputeRootSignature(&passes.root);
        l.SetPipelineState(&passes.pack);
        l.SetComputeRoot32BitConstants(0, 12, constants.as_ptr().cast(), 0);
        l.SetComputeRootDescriptorTable(1, pack_table);
        l.Dispatch(groups[0], groups[1], 1);
    }
    crate::barriers::record_textures(l, &around.iter().map(|a| a[1]).collect::<Vec<_>>());

    // 2. The denoiser.
    let out_around = crate::barriers::srv_to_uav_around(&owned.denoised);
    crate::barriers::record_textures(l, &[out_around[0]]);
    let (world_to_view, projection) = matrices(&view, view.position, near, far);
    let mut specular = DispatchIndirectSpecular {
        header: Header::new(DISPATCH_DENOISER_INDIRECT_SPECULAR),
        signal: Signal {
            input: ffx::resource(&owned.signal, ffx::STATE_COMPUTE_READ),
            output: ffx::resource(&owned.denoised, ffx::STATE_UNORDERED_ACCESS),
            checkerboard_origin: 0,
        },
    };
    let read = |t: &ID3D12Resource| ffx::resource(t, ffx::STATE_COMPUTE_READ);
    let d = DispatchDenoiser {
        header: Header { kind: DISPATCH_DENOISER, next: &mut specular.header },
        command_list: l.as_raw(),
        linear_depth: read(&owned.depth),
        motion_vectors: read(&owned.vectors),
        normals: read(&owned.normals),
        specular_albedo: read(&owned.specular),
        diffuse_albedo: read(&owned.diffuse),
        motion_vector_scale: [1.0, 1.0, 1.0],
        // The title's jitter is in full-size pixels.
        jitter: [
            upscale.jitter[0] * size[0] as f32 / full[0] as f32,
            upscale.jitter[1] * size[1] as f32 / full[1] as f32,
        ],
        camera_position_delta: delta,
        view: world_to_view,
        projection,
        // The far plane (sky) passes through.
        linear_depth_bounds: [near, far * 0.999],
        render_size: size,
        frame_index: kept.frame_index,
        flags: if reset { dispatch_flags::RESET } else { 0 },
    };
    let result = {
        let mut context = denoiser.context.lock().unwrap_or_else(|e| e.into_inner());
        // SAFETY: our context, an open host list, live resources, a chain alive for the call.
        unsafe { (api.dispatch)(&mut *context, &d.header) }
    };
    crate::barriers::record_textures(l, &[out_around[1]]);
    // The list's run needs the context: destroyed only after it.
    list.hold(Box::new(denoiser));
    drop(held);
    if result != ffx::OK {
        kept.failed = true;
        tracing::warn!(result, "FSR Ray Regeneration: the denoiser dispatch failed, denoising off");
        // The pack ran; the title's radiance is untouched.
        return true;
    }

    // 3. Write back into the title's radiance.
    let radiance_around = crate::barriers::srv_to_uav_around(&radiance);
    crate::barriers::record_textures(l, &[radiance_around[0]]);
    // SAFETY: as for the pack.
    unsafe {
        l.SetDescriptorHeaps(&[Some(back_heap.clone())]);
        l.SetComputeRootSignature(&passes.root);
        l.SetPipelineState(&passes.write_back);
        l.SetComputeRoot32BitConstants(0, 12, constants.as_ptr().cast(), 0);
        l.SetComputeRootDescriptorTable(1, back_table);
        l.Dispatch(groups[0], groups[1], 1);
    }
    crate::barriers::record_textures(l, &[radiance_around[1]]);
    #[cfg(feature = "diagnostics")]
    if let Some(mut copies) = dump {
        copy_out(
            device,
            l,
            &[
                ("signal", &owned.signal),
                ("depth", &owned.depth),
                ("vectors", &owned.vectors),
                ("normals", &owned.normals),
                ("specular", &owned.specular),
                ("diffuse", &owned.diffuse),
                ("denoised", &owned.denoised),
                ("radiance-out", &radiance),
            ],
            &mut copies,
        );
        tracing::info!(frame, "FSR Ray Regeneration: this frame's textures copied for the dump");
        *PENDING.lock().unwrap_or_else(|e| e.into_inner()) = Some(Pending { frame, copies });
    }

    let n = DENOISED.fetch_add(1, Relaxed) + 1;
    if [1, 600, 6000].contains(&n) {
        tracing::info!(
            denoised = n,
            skipped = SKIPPED.load(Relaxed),
            size = ?size,
            near,
            far,
            jitter = ?d.jitter,
            "FSR Ray Regeneration: reflections denoised before the title's spatial filter"
        );
    }
    true
}

// Diagnostics: the raw dump. A file named `rrgen` in the capture folder (`LARP_CAPTURE`): the
// next denoised frame copies the title's radiance and hit distance as given, the pack's six
// outputs, the denoiser's output and the radiance as written back into readback buffers on
// the same list; eight frames later (the list has run) they are written to the folder as
// `rrgen-<frame>-<name>-<w>x<h>-f<format>.raw`, rows packed, and the file is removed.

#[cfg(feature = "diagnostics")]
struct Pending {
    frame: u64,
    copies: Vec<(&'static str, ID3D12Resource, D3D12_PLACED_SUBRESOURCE_FOOTPRINT, [u32; 2])>,
}
// SAFETY: readback buffers; reached under `PENDING`'s lock.
#[cfg(feature = "diagnostics")]
unsafe impl Send for Pending {}

#[cfg(feature = "diagnostics")]
static PENDING: std::sync::Mutex<Option<Pending>> = std::sync::Mutex::new(None);

/// Whether this frame's textures are dumped: the file `rrgen` was there (it is taken).
#[cfg(feature = "diagnostics")]
fn dump_asked() -> bool {
    crate::capture::folder().is_some_and(|f| std::fs::remove_file(f.join("rrgen")).is_ok())
}

/// Records copies of `textures` (each in the shader-resource layout) into readback buffers.
#[cfg(feature = "diagnostics")]
fn copy_out(
    device: &ID3D12Device,
    l: &ID3D12GraphicsCommandList,
    textures: &[(&'static str, &ID3D12Resource)],
    into: &mut Vec<(&'static str, ID3D12Resource, D3D12_PLACED_SUBRESOURCE_FOOTPRINT, [u32; 2])>,
) {
    use crate::barriers::{ACCESS_COPY_SOURCE, LAYOUT_SHADER_RESOURCE, WHOLE, around, record_textures};
    for &(name, t) in textures {
        let [there, back] = around(t, WHOLE, LAYOUT_SHADER_RESOURCE, ACCESS_COPY_SOURCE);
        record_textures(l, &[there]);
        if let Some((buffer, footprint)) = crate::capture::read_back(device, l, t) {
            // SAFETY: a live resource.
            let d = unsafe { t.GetDesc() };
            into.push((name, buffer, footprint, [d.Width as u32, d.Height]));
        }
        record_textures(l, &[back]);
    }
}

/// Writes a dump whose list has run (eight frames on), if one waits.
#[cfg(feature = "diagnostics")]
fn write_pending(frame: u64) {
    let mut pending = PENDING.lock().unwrap_or_else(|e| e.into_inner());
    if pending.as_ref().is_none_or(|p| frame < p.frame + 8) {
        return;
    }
    let Some(p) = pending.take() else { return };
    let Some(folder) = crate::capture::folder() else { return };
    for (name, buffer, footprint, size) in p.copies {
        let f = footprint.Footprint;
        let texel = match f.Format {
            DXGI_FORMAT_R16G16B16A16_FLOAT => 8,
            _ => 4,
        };
        let row = size[0] as usize * texel;
        let mut data = std::ptr::null_mut();
        // SAFETY: the list that copied into the buffer has run; the mapping spans its rows.
        unsafe {
            if buffer.Map(0, None, Some(&mut data)).is_err() {
                continue;
            }
            let pitch = f.RowPitch as usize;
            let all = std::slice::from_raw_parts(data.cast::<u8>(), pitch * (size[1] as usize - 1) + row);
            let mut packed = Vec::with_capacity(row * size[1] as usize);
            for y in 0..size[1] as usize {
                packed.extend_from_slice(&all[y * pitch..y * pitch + row]);
            }
            buffer.Unmap(0, None);
            let path = folder.join(format!("rrgen-{}-{name}-{}x{}-f{}.raw", p.frame, size[0], size[1], f.Format.0));
            match std::fs::write(&path, &packed) {
                Ok(()) => tracing::info!(path = %path.display(), "FSR Ray Regeneration: dumped"),
                Err(e) => tracing::warn!(path = %path.display(), "FSR Ray Regeneration: dump failed: {e}"),
            }
        }
    }
}
