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
}

pub fn mode() -> Mode {
    static MODE: OnceLock<Mode> = OnceLock::new();
    *MODE.get_or_init(|| match std::env::var("LARP_FSR_RAYREGEN").ok().as_deref().map(str::trim) {
        Some("probe") => Mode::Probe,
        Some("1" | "on" | "gather") => Mode::Gather,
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
    mode() == Mode::Gather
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
