//! Every `LARP_*` variable the layer reads: its name, a line about it, its
//! default, and how its value is read (after our AMD VIctory fork's switch
//! catalog). The start-of-run configuration line (`crate::configline`) says
//! each one's default from here, and the in-run A/B (`crate::ab`) asks here
//! whether a switch it is given can change while the title runs.
//!
//! The line is taken from the comment where the variable is read, which says
//! more. The variables are read in every crate of the workspace; the list is
//! kept here, where the line that logs them is, and a test reads the
//! workspace's sources so that none is added without its entry.

/// How a variable's value is read.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Reads {
    /// `crate::asked!`: on with `1` alone, asked where it acts; `LARP_AB` may
    /// turn it on and off while the title runs.
    Asked,
    /// `crate::asked_on!`: off with `0` alone, asked where it acts; `LARP_AB`
    /// may turn it.
    #[allow(dead_code)] // (no switch is read so yet)
    AskedOn,
    /// On with `1` alone, read once.
    One,
    /// Off with `0` alone, read once.
    Zero,
    /// On when set to anything but `0` or nothing, read once.
    NotZero,
    /// On when set at all, `0` too, read once.
    Set,
    /// A value: a folder, a file, a number, a list or a word.
    Value,
}

/// What is known of a variable.
pub(crate) struct About {
    /// What it does, in a line.
    #[cfg_attr(not(test), allow(dead_code))]
    // (for a reader of this file, and the panel to come)
    pub text: &'static str,
    /// What is in force when it is not set: `off`, `on`, a number, or words.
    pub default: &'static str,
    pub reads: Reads,
    pub tuning: Option<(crate::tuning::Scope, &'static str)>,
}

const fn off(name: &'static str, reads: Reads, text: &'static str) -> (&'static str, About) {
    (
        name,
        About {
            tuning: None,
            text,
            default: "off",
            reads,
        },
    )
}

const fn on(name: &'static str, reads: Reads, text: &'static str) -> (&'static str, About) {
    (
        name,
        About {
            tuning: None,
            text,
            default: "on",
            reads,
        },
    )
}

const fn value(
    name: &'static str,
    default: &'static str,
    text: &'static str,
) -> (&'static str, About) {
    (
        name,
        About {
            tuning: None,
            text,
            default,
            reads: Reads::Value,
        },
    )
}

/// The launcher reads this same table. An explicit value takes priority in
/// normal use. Compatibility mode leaves the original reader at its fallback.
const fn tuned(
    name: &'static str,
    reads: Reads,
    scope: Scope,
    enabled: &'static str,
    text: &'static str,
) -> (&'static str, About) {
    (name, About { text, default: "auto", reads, tuning: Some((scope, enabled)) })
}

use crate::tuning::Scope::{self, Adapter, Memory, Runtime};
use Reads::{Asked, NotZero, One, Set, Value, Zero};

/// By name without `LARP_`, in order.
#[rustfmt::skip]
const SWITCHES: &[(&str, About)] = &[
    value("AB", "unset", "Diagnostics builds: <seconds>,<switch>[,..] turns the named switches on and off while the title runs, every combination in turn, with a phase line at each phase's end; screen<seconds>,<switch>[,..] does it by a 12-run screening design. Only switches read as `asked` here can be named."),
    off("AB_NOOP", Asked, "Changes nothing. A self A/B of it (LARP_AB=30,LARP_AB_NOOP) reads the measurement's own noise: its effect must be 0 within its error."),
    value("AFTERMATH", "unset", "NVIDIA Aftermath's crash dumps are written to this folder (builds with the aftermath feature; not under Wine)."),
    value("AFTERMATH_PATH", "unset", "The folder of the Aftermath library, when it is not beside the program."),
    value("AGILITY", "the Agility SDK beside the program", "0, off or system: Windows' own Direct3D 12 runtime in place of the Agility SDK's beside the program, to tell a device removal that goes with that runtime from one that does not. Buffer views are then made by element (upstream larp c3f96fc)."),
    off("ALIAS_POOL_DUMP", One, "The report of the title's alias pool also lists the ranges its buffer copies and windows cover."),
    value("ALIAS_SHARE", "by the card's budget", "1 or 0: whether the host copies of the title's alias pool share memory as the title's resources share pages. Unset, they do only on a card with a small budget."),
    on("ALIAS_SYNC", Zero, "Order texture alias activation and discard within a command batch. Preserves layouts and access masks."),
    off("APU_PITCH_HOLD", NotZero, "A pitch ramp below 2^-18 per frame holds the sample-rate converter's pitch, as the hardware does; unset, the pitch moves toward its target by the ramp however small it is. Such ramps are logged either way."),
    off("ASK_WHY", One, "Diagnostics builds: every refresh of a host copy is classified by who asked for it, its declared bytes and the title's events over them."),
    value("AUDIO_DUMP", "unset", "A folder on this PC: what the XMA decoder writes into each context's output ring is saved as WAV files there, with a markers.csv of voice starts, ends, straddling and bad frames, and this process's own output as mix.wav, to count clicks and dropouts offline. A share is refused."),
    value("AUDIO_DUMP_MB", "3072", "The most LARP_AUDIO_DUMP writes of voice audio, in MB."),
    off("AUDIO_LOCK", NotZero, "The APU heap (the title's XMA input and rings) is held in the working set, up to 1 GiB, so audio does not wait on paged-out memory in long sessions (crackle on a burst of new voices; upstream larp 69d088d)."),
    off("BCPACK_OLD_BC7", One, "BC7 blocks built from a BCPack dictionary are read as before upstream larp 7aecddd (every index one pixel early), for A/B. Part of the DirectStorage store's identity."),
    off("BORDERLESS", One, "The window the picture is shown in starts as a borderless window over its monitor, as after Alt+Enter, which still switches it back and forth."),
    off("BORDERLESS_COMPOSED", One, "The borderless window is one pixel short of the monitor, so Windows composes it instead of flipping it directly (as it is by itself when the swap chain is larger than the monitor)."),
    off("BORDERLESS_EXACT", One, "The borderless window is the monitor's whole height even when the swap chain is larger than the monitor or LARP_NO_TEARING is set."),
    on("BYTE_OFFSET_VIEWS", Zero, "Buffer views are placed by byte offset where the driver offers it (ID3D12Device15). LARP_BYTE_OFFSET_VIEWS=0: by element, as on a driver without it (RX 6000 cards)."),
    value("CACHE_DIR", "the user's cache folder", "The folder for all derived data (translated shaders, pipeline blobs, the DirectStorage store). Always outside the repository."),
    value("CAPTURE", "unset", "Presented frames whose number is a power of two are saved in this folder as PNG files at half size; F7, or a file named now in it, saves the next frame."),
    value("CAPTURE_FRAMES", "unset", "A list of frame numbers saved too, their draws traced at debug level; a single number is also how many frames a capture on demand takes."),
    off("CAPTURE_FULL", One, "With LARP_CAPTURE: save the presented picture at its full resolution. Target dumps stay at half size. For picture checks only, since readback and PNG encoding disturb timing."),
    off("CAPTURE_WORLD", Set, "With LARP_CAPTURE: every 16th frame before the world and every 8th in it is saved."),
    value("CAPTURE_WORLD_EVERY", "8", "With LARP_CAPTURE_WORLD: every nth frame in the world is saved instead of every 8th."),
    off("CARD_PROGRAMS", One, "With LARP_CARD_TIMES, include raw GPU ticks and mark counts for every draw pipeline and compute program in each report. Adds substantial logging."),
    value("CARD_STAGE", "off", "Experimental local staging for small buffer uploads. Use feed, objects or both. Only reusable arenas use card memory, up to 128 MiB per group and subject to the memory budget and host support."),
    off("CARD_TIMES", NotZero, "Time GPU work by program, group and recording phase where available. Show the initial workload settings and compare whole buffer uploads requested at unlock with the bytes inside those locks."),
    off("COMPATIBILITY", One, "Use the original synchronization, allocation and translation paths. Disables automatic performance tuning and its individual overrides. Leaves display settings alone."),
    on("CONFIG_LINE", Zero, "The start of every run writes the build and every LARP_* variable the process was given, sorted, with the catalog's default of each switch it knows. LARP_CONFIG_LINE=0 is a log without these lines; nothing else changes."),
    off("COPY_SCAN", Asked, "Record each disjoint copy run in destination order using the sort from the planner. Scatter still groups by source."),
    tuned("COPY_SLAB", Value, Memory, "both", "Place 64 KiB copies in shared heaps. Use card for uploaded copies, mapped for mirrored copies, both or off. Individual buffers remain the fallback."),
    value("CORES", "fast", "Where threads may run: fast (the title's threads and the frame threads on the host's better cores), title (the title's console masks translated to host cores), free (nothing bound)."),
    off("D3D12_DEBUG", Set, "The D3D12 debug layer, in every build."),
    off("D3D12_DRED", Set, "Device-removed extended data: the host keeps each list's commands by kind and how far the card came, for the report of a removed device; host objects are named."),
    off("D3D12_GBV", Set, "With LARP_D3D12_DEBUG: GPU-based validation, and the pipeline watchdog is fed whatever a frame takes."),
    value("DATA_DIR", "the user's data folder", "The folder for what titles write and must keep (saves, settings). Never inside the cache."),
    value("DENORMALS", "flush", "keep: title threads keep denormal floats; unset, they start with flush-to-zero and denormals-are-zero, as on the console (audio decaying into denormals otherwise costs ever more processor time and crackles in long sessions)."),
    value("DLSS_JITTER", "unset", "negate: the jitter given to DLSS has its sign turned."),
    off("DLSS_LOG", One, "NGX writes its own log lines."),
    value("DLSS_PATH", r"dlss\ beside larp.exe, else the game's folder, the first with nvngx_dlss.dll", "The folder of the DLSS model, searched after the program's own."),
    value("DLSS_PRESET", "M", "The DLSS preset, as a letter or its number."),
    off("DMA_TIMES", One, "With CARD_TIMES on native Windows, measure the COPY queue and estimate how long its work overlaps the gaps after graphics submissions. Requires copy timestamp support and a COPY queue."),
    off("DRAW_PREP", Asked, "Try a cheaper per-thread lookup for placed view shapes and avoid empty table searches. All shapes are still compared in full and all readiness work stays in place."),
    on("DSP_CONVOLVE", Zero, "0: the console DSP's mono convolutions (the speakers in the world: TVs, the far side of a phone call) are left silent instead of computed on the CPU (upstream larp 7bf92cb), against crackling sound."),
    value("DSP_GAIN", "1", "0 to 4: the computed DSP convolutions (TVs, phone calls) are scaled by this on top of the title's own gains; below 1 for ones that clip."),
    off("DSTORAGE_CACHE_CHECK", One, "Diagnostics builds: a hit of the DirectStorage store is decoded as well and the two compared."),
    value("DSTORAGE_CACHE_GB", "256", "The most the DirectStorage store of decoded results keeps on disk, in GB."),
    value("DUMP_DRAW_BYTES", "unset", "Diagnostics builds: <hash>[:<follow>..][,..]: the bytes the draws of these programs read are dumped with a captured frame."),
    off("DUMP_TARGETS", Set, "Diagnostics builds, with LARP_CAPTURE: the targets, cells and bytes of every captured frame are dumped, not only of one asked for on demand."),
    value("DXIL", "the newest Windows SDK's", "The dxil.dll the offline translator's validator loads (larp translate --validate)."),
    on("EARLY_DEPTH", Zero, "Pixel programs eligible for early depth tests are marked for them. LARP_EARLY_DEPTH=0: none is (an instrument for a pair of runs). Part of the shader translations."),
    value("EMIT_DUMP", "unset", "larp translate --list: every emitted shader is written to this folder as a file."),
    on("FAST_HEAP_TABLES", Zero, "A fast check of the cached heap buffer and view shift tables before they are built again (upstream larp 28df1ee). LARP_FAST_HEAP_TABLES=0 (or off): as before."),
    tuned("FEED_FAST", One, Runtime, "1", "Reuse empty upload queues after submissions and avoid per-write allocations for complete ranges. Keeps copy ranges and order."),
    tuned("FEED_HANDOFF", Asked, Runtime, "1", "With FEED_STRIPES, count all pending pieces per arena and release the lanes before appending their ranges to a submission."),
    tuned("FEED_LOCAL", Asked, Runtime, "1", "With FEED_STRIPES, let a central write drain only the lanes that could touch its bytes. Submissions still drain every lane."),
    value("FEED_SPIN", "off", "With FEED_STRIPES, allow 16, 64 or 256 short lock retries before blocking a producer. Longer waits always use the ordinary mutex."),
    tuned("FEED_STRIPES", Value, Runtime, "4k", "Stage disjoint write-backs independently with 1k, 4k, 16k or 64k granularity. Use off for a shared queue. Overlapping ranges stay ordered."),
    on("FG_HUDLESS", Zero, "With frame generation on, the presented picture is copied in front of the title's interface composite and given to the generator as the colour without the interface, so the interface is not generated between frames. LARP_FG_HUDLESS=0: no copy, frame generation as before it (upstream larp 0739949, 334be94)."),
    on("FG_HUDLESS_LAYOUT", Zero, "Use the interface composite's render target layout when the submitted lists still report the last present's common layout."),
    on("FG_PACE_MADE", Zero, "The pictures frame generation shows after the first generated one are paced from when the card has made it, not from the title's present (even gaps on screen). LARP_FG_PACE_MADE=0: from the present, as before (upstream larp ba5dd55)."),
    on("FG_PRESENT_QUEUE", Zero, "Start with FSR 2x to pace picture pairs from GPU completion on a separate presentation queue. Uses extra video memory. Unavailable in diagnostics builds."),
    value("FIRST_PERSON", "the saved setting", "Overrides the setting for this run: on or off, the title's first-person view (on foot and driving; F7 switches it too)."),
    on("FOLD_SENDS", Zero, "The layer's lists sent to the graphics queue ahead of a graphics-queue submission (uploads into texture objects, mip handles' copies, texture event uploads, readback objects' bytes up, card copies brought up to date) go as the first lists of the submission's own ExecuteCommandLists, not one call each (the card idles at each call: 16 to 10.9 calls a frame, the median frame about 0.5 ms shorter). LARP_FOLD_SENDS=0: one call each, as before. The periodic lines count the lists held, folded and sent apart first."),
    value("FRAME_GENERATION", "the saved setting", "Overrides the setting for this run: off, 2x, 3x or 4x pictures generated between the title's frames."),
    value("FRAME_GENERATOR", "the saved setting", "Overrides the setting for this run: dlss, fsr or xess generates the pictures between the title's frames (xess: Intel's swap chain, made at the start)."),
    value("FRAME_RATE", "the saved setting", "Overrides the setting for this run: 30, 40 or 60 frames a second the title aims for."),
    off("FRAME_SAMPLES", One, "Logs the meter's present intervals in order, in microseconds, every five seconds, with whole counts of recorded draws, drops and exhausted list budgets. No per-draw timing."),
    value("FSR_PATH", r"fsr\ beside larp.exe, else larp.exe's folder, else the game's folder, the first with amd_fidelityfx_loader_dx12.dll", "The folder of amd_fidelityfx_loader_dx12.dll and the effect libraries beside it; with none found, FSR and FSR frame generation are not there."),
    value("FSR_VERSION", "the newest the runtime offers", "The FSR upscaler AMD's runtime makes the title's context with: a version it offers by name (4.1.2) or by its first numbers (3.1 takes 3.1.x); one it does not offer leaves the pick to the runtime. FSR frame generation keeps its own."),
    value("GAME_DIR", "unset", "The game's folder, for the commands that take no path."),
    on("GEOMETRY_WHOLE", Zero, "Use whole buffers for streamed geometry. Avoids mapping transfers while using more video memory."),
    value("GI_QUALITY", "the saved setting", "Experimental global illumination quality for this run. Accepts only low. Leave unset for the usual quality."),
    off("GPU_TIMING", Set, "Diagnostics builds: each list of a submission runs and is timed on its own, slow ones logged with their commands. In every build, set at all, nothing is sent ahead: submissions and presents settle their flights at once."),
    value("GUARD_HOT", "20 under Wine, 0 elsewhere", "Milliseconds a guarded block rests unguarded after a write fault opened it soon after its guarding, counted as written meanwhile (0: off). Under Wine a fault and a protection change cost far more than on Windows."),
    tuned("HALF_PAIRS", One, Adapter, "1", "On the tested Navi 31 driver only, translate the aligned matrix program's own half sums and products as native half operations. Keeps fused operations widened."),
    tuned("HEAP_AHEAD", Value, Memory, "1", "Make the next heap on a worker when a pool runs low. Use 1 to enable it, report to measure demand only, or 0 to disable it."),
    tuned("HEAP_AHEAD_UPLOAD_HEAPS", Value, Memory, "7", "Number of upload heaps to prepare at startup, from 0 to 64 and subject to the upload memory limit."),
    value("HEAP_AHEAD_UPLOAD_MB", "1024", "With LARP_HEAP_AHEAD=1: upload heaps are not released while they hold no more than this many MB (256 to 8192)."),
    off("HEAP_CHECK", One, "Diagnostics builds: what went up of the graphics heap is checked against title memory at each flip and at each list's submission."),
    value("HEAP_FIRST_LANE", "pixel on an RX 6000 card, 0 elsewhere", "0, pixel (or 1) or all: the programs in which a heap index without the non-uniform mark is read as one value for the wave before its handle is made, of those LARP_HEAP_NONUNIFORM leaves out (RDNA 2's driver makes wrong addresses from some in pixel programs; larp-amd's fix). all is the form LARPSLOP shipped first (0.1.2): in compute programs it hands lanes slots not theirs. Part of the shader translations."),

    tuned("HEAP_INDEX", Asked, Runtime, "1", "Update the buffer view index for large batches on a worker while resolving views. Keep every view lookup and upload in the same order."),
    value("HEAP_NONUNIFORM", "3e28ebd6128bd351,3e7c51f5a390d0f0 on an RX 6000 card, 0 elsewhere", "0, compute, all or program hashes (16 hex digits, comma-separated): the programs whose heap indices (but constants) are all marked non-uniform (RDNA 2's driver makes wrong addresses from some; the first-lane read did not stop it in compute 3e28ebd6128bd351 and 3e7c51f5a390d0f0). compute and all are tests: AMD's compiler faults making one compute program so on an RX 7900 XTX. Part of the shader translations."),
    tuned("HEAP_REUSE", Asked, Runtime, "1", "Rebuild only changed index rows after resolving the buffer views selected by every pass. Keeps the same holds and refreshes."),
    tuned("HEAP_SEARCH", Asked, Runtime, "1", "Use an ordered index of watched buffer ranges to find the views touched by a change. Large batches retain the full scan."),
    tuned("HEAP_SPANS", Asked, Runtime, "1", "Keep the outer limits of each buffer span alongside its endpoint counts. Refresh exactly the original ranges."),
    off("HEAP_STATS", One, "Reports memory headroom, free ranges in texture heaps, placements and texture cache activity every 30 seconds. The pool walk can briefly delay allocations."),
    value("HITCH_MS", "unset", "Log frames at or above this many milliseconds (minimum 20) alongside ordinary frames. Includes pipeline waits, object creation, page faults, write-combined heap commits and lock waits, buffer creation and mapping times, and present interval percentiles through p99.9."),
    value("HOST_MAX_WAVE", "the card's widest", "Shaders are translated as on a host whose waves have at most this many lanes (32: the form NVIDIA runs, on a card that also runs 64). Read once when the device is made; part of the translations."),
    off("HOST_RDNA", One, "larp translate: translates as for an AMD RDNA card (LARP_RDNA_FLOAT's forms), as a run on one does."),
    value("HOST_STALL", "unset", "report (or 1): the host calls that make heaps and placed buffers are timed; each of 20 ms or more is logged (at most 200 a run), with a summary at exit (unset: off)."),
    on("IME_DETACH", Zero, "The window is detached from the input method editor, so a held key writes no candidates over the title. LARP_IME_DETACH=0: left as Windows made it."),
    off("INDIRECT_CLAMP", One, "Diagnostic for #23. Limit indirect work in the five reported lighting programs. This costs an extra compute pass for each affected call and may omit lighting. The debug log counts changes across all clamped records."),
    value("INPUT_SCRIPT", "unset", "A file of pad actions by time, played on the first pad slot."),
    on("JOIN_EDGES", Zero, "Empty edge blocks are left out of a translated program, so a loop whose exits meet at one join has one exit block (fewer registers on AMD's compiler). On by default on Windows, off under Wine; 1 or 0 says otherwise. Part of the shader translations (the cache keys on it)."),
    on("KEEP_DRAWN_PIPELINES", Zero, "Keep graphics pipelines used in earlier runs resident while system commit has 4 GiB to spare. Includes the requested variants in quad-pipelines.txt even when missing from drawn-pipelines.txt. Set to 0 to disable retention."),
    off("KEEP_GAME_TAA", One, "The title's own TAA stays as its settings say while DLSS or FSR upscales; unset, it is turned off then, as two temporal passes blur the picture."),
    value("KEEP_GRAPHICS_PIPELINES", "keep_graphics_pipelines in settings.ini, off", "1: every graphics pipeline made ahead of its first draw stays in memory (more memory, no wait at a first draw); 0: only its blob is kept. Overrides the [layer] setting."),
    off("KEPT_CHECK", One, "Diagnostics builds: a texture change answered from the kept levels is still read and detiled, and its pieces' hashes are compared with what filled the kept texture."),
    off("KEPT_HOLD", One, "Where the card's use is past the layer's target without the streamed textures' heaps (a small card), the kept mip textures are kept up to the budget's reserve (a sixteenth of it; LARP_KEPT_MIPS_MB if set) instead of being dropped for free space down to nothing kept: dropping them could not bring the use under, and every texture the title takes back would be read, detiled and copied again (the CPU's time each frame). A test switch: the kept bytes add to what a card already past its budget has moved to the PC's memory."),
    value("KEPT_MIPS_MB", "what the card's budget leaves", "The most the store of kept mip levels holds, in MiB."),
    value("KEYS_LAYOUT", "the saved setting", "Overrides the setting for this run: pc (the PC keyboard and mouse layout) or pad (each key a pad button, as larp had)."),
    off("KEYS_TRACE", One, "Log seat changes, whether the character changed, and the active control layout. This excludes key presses, button values, stick positions and character identifiers."),
    off("LEGACY_NONZERO", One, "Experimental AMD shader translation for three lighting compute programs. Drop legacy multiply zero guards whose compared factor is a decoded byte or a whole number plus one half, which is never zero. Requires the legacy product form and the standard optimizations. Changes only those programs' cache keys."),
    value("LIST_BENCH_DIR", "unset", "Tests only (ignored by default): a populated pipeline cache folder the pipeline list's timing test reads."),
    off("LIST_BUDGET_POOL", One, "Experimental placement of command list budget buffers in separate zeroed 16 MiB heaps for mapped and card memory, with a 64 MiB limit on each pool."),
    value("LOAD_SLAB", "off", "Experimental buffer placement for loading. objects places 128 KiB to 2 MiB uploaded copies in up to 64 MiB of heaps. scratch places the first 256 KiB command list chunks in up to 48 MiB of GPU upload heaps. both enables both."),
    value("LOCAL_SHADOW_QUALITY", "the saved setting", "Experimental shadows from local lights for this run. Accepts only low. Leave unset for the usual quality."),
    value("LOD_SCALE", "the saved setting", "Experimental object detail distance for this run. Accepts only 0.75. Leave unset for the usual distance."),
    value("LOG", "info (diagnostics builds: info,larp=debug)", "The log filter, as tracing's EnvFilter reads it (falls back to RUST_LOG). A release build logs info and above whatever it asks."),
    on("LOOP_EXIT", Zero, "A translated loop whose back edge is a block of its own leaves through its own exit at the iteration limit instead of returning from the program at the latch (fewer registers on AMD's compiler). On by default on Windows, off under Wine; 1 or 0 says otherwise. Part of the shader translations (the cache keys on it)."),
    off("LOOP_LIMIT_KEEP", One, "A pixel at a translated loop's limit returns what it has instead of being discarded. Part of the shader translations."),
    off("LOOP_REPORT", NotZero, "Diagnostics builds: every translated loop that ends at the loop limit and not by its own test is named once. Part of the shader translations."),
    value("LOW_MEMORY", "kept when the host's memory lands there", "keep or leave: whether the free part of the low 4 GiB is reserved at the start for the title's 32-bit memory. Unset: only when the host's own memory lands below 4 GiB (Windows' bottom-up address randomization off), and not under Wine."),
    value("MARKERS", "with LARP_D3D12_DRED", "Markers in the host lists: an event around each of the title's render phases and the layer's passes (upscaler, frame generation, the present's copy, the layer's own lists) and around each submission, in the public PIX string form (PIX shows them in a capture); with LARP_D3D12_DRED the report of a removed device names the innermost one the card was in. 1: on; 0: off, with LARP_D3D12_DRED too; unset: on with LARP_D3D12_DRED."),
    tuned("MATRIX_ROUND", Value, Adapter, "wide", "1 or wide: on AMD, shorten nearest-even half rounding in the aligned matrix multiply (1), or also selected lighting, filter and matrix programs (wide). Only affected translations change."),
    off("MEMORY_ORPHANS", One, "The minute memory line's numbered host copies that only their table holds are let go (upstream larp 4778214)."),
    off("MESH_EDGE_FLAGS", One, "A mesh primitive's corner is read as a 9-bit vertex index with its edge flag above it, not as ten bits of index. Part of the shader translations."),
    tuned("MESH_EXPORT_ONCE", One, Adapter, "1", "On AMD, export final triangle indices once per thread in eligible mesh shaders. Changes the shader cache key."),
    off("MESH_STATS", One, "With LARP_CARD_TIMES, sample mesh and pixel invocation counts when supported. Adds GPU queries and can change timings."),
    off("MESH_STRICT_LIMITS", One, "Skip draws whose translated mesh shader exceeds the 32 KiB output or 28 KiB shared memory limit. Graphics may be missing. Toggling this option changes mesh shader cache keys."),
    value("MOUSE", "the saved setting", "Overrides the setting for this run: 1 or on, the mouse turns the camera (as the right stick, the pointer held in the window); 0 or off, it does not."),
    value("MOUSE_CURVE_POWER", "2", "The mouse look's curve, 0.2 to 8: the stick is the mouse's speed to the 1/this power (1 a straight line, more a quicker start)."),
    value("MOUSE_DEADZONE", "0.2", "The mouse look's least stick, 0 to 0.9: the title's own dead zone, which the smallest mouse motion jumps over."),
    value("MOUSE_FULL", "6000", "The mouse look's speed for the full stick at sensitivity 1, in mouse counts a second."),
    value("MOUSE_INVERT", "the saved setting", "Overrides the setting for this run: 1 or on, the mouse moved up looks down."),
    value("MOUSE_SENSITIVITY", "the saved setting", "Overrides the setting for this run: a factor on the mouse look's speed, 0.05 to 10."),
    off("NAME_OBJECTS", Set, "Host objects are given names, for captures and crash reports."),
    off("NATIVE_ULTRAWIDE", One, "With LARP_RESOLUTION=3440x1440, 5120x1440 or 3840x1200: the game draws at that size and shape, its interface kept 16:9 in the middle (Series X, the retail build). Filled only once DLSS, FSR or XeSS shows its camera and size are native; until then, or if not, the picture keeps its shape between bars. LARP_STRETCH is not used with it."),
    off("NOTE_BUFFERS", One, "Host objects of 1 MiB or more are logged as they are made and as they go."),
    off("NO_TEARING", One, "The swap chain is made without tearing, and the borderless window is composed (as LARP_BORDERLESS_COMPOSED); for displays that lose the signal at Alt+Enter."),
    off("ONE_QUEUE", One, "The title's compute queues' submissions run on the graphics host queue too, in the order they are submitted. Read once when the queues are made."),
    on("OPT_COPY_BATCH", Zero, "Disjoint copies are sent together, contiguous ones joined, with enhanced barriers across runs (upstream larp e9daac5). LARP_OPT_COPY_BATCH=0 (or off): as before."),
    on("OPT_LIST_REUSE", Zero, "A recycled command list is cleared once, its recycling locks batched (upstream larp cc0d9dd). LARP_OPT_LIST_REUSE=0 (or off): as before."),
    on("OPT_RELEASE_HELD", Zero, "Objects a finished submission held are released without blocking, the release-only ones on a background reaper thread within a 64 MiB budget (upstream larp 45002a1, ecc6949, 8a34675, 9d68c33). LARP_OPT_RELEASE_HELD=0 (or off): released where they finish, as before."),
    on("OPT_VIEW_MIRROR", Zero, "The host heap's made-view table is sharded, and a slot already holding the same null view is not written again (upstream larp b65a2f4). LARP_OPT_VIEW_MIRROR=0 (or off): as before."),
    value("OWNERLESS_VIEWS", "1048576", "Placed views no shape record holds are kept up to this many, the oldest dropped (0: all, as before upstream larp 97bf394; kept for the run they grew to 16.7 GB in 70 minutes)."),
    off("PERF_OVERLAY", NotZero, "The performance panel is shown from the start (F9 shows and hides it)."),
    tuned("PIPELINE_BLEND", Value, Adapter, "wide", "Warm mesh blend variants in the persistent disk cache at startup. 1 tries up to 128 recipes. wide extends that to 384 using repeated transitions with the same pixel outputs. family can fill unused slots within that limit from related program names. targets includes family and uses up to 16 remaining slots for matching shaders seen with several render targets and a recorded single-target state. Draws always use the pipeline the title requested."),
    on("PIPELINE_BLOBS", Zero, "Compiled pipelines are kept on disk and loaded from there. LARP_PIPELINE_BLOBS=0: every pipeline is made anew and none is kept (Mesa RADV on RDNA2 under Wine drew corrupted geometry from blobs)."),
    value("PIPELINE_CACHE_DIR", "pipelines in the cache folder", "The folder of the pipeline blobs and lists, in place of the cache's; overrides pipeline_cache_dir of the [layer] section in settings.ini."),
    value("PIPELINE_HOLD_PRIORITY", "below", "normal or below: the priority of the threads that make pipelines while the title is held at its menu; below normal always from then on."),
    value("PIPELINE_LET_GO_S", "120", "A host pipeline still being made after this many seconds (a driver's compile that does not end) is let go: the title is no longer held at its menu or loading screen for it, and its draws are dropped while it is not made (0: never; fractions taken)."),
    off("PIPELINE_MEMORY_CAP", NotZero, "The threads that make host pipelines are also capped by the PC's memory, as upstream larp counts them from v1.1.11 on (4 up to 16 GB, 6 up to 24, 12 up to 32, 16 up to 64, 24 above; up to one for every processor while the title is held at its menu): for a PC that runs out of memory while pipelines are made. LARP_PIPELINE_WORKERS wins over it."),
    off("PIPELINE_PROGRESS", One, "The count of pipelines made and to make, shown at the top while they are made, is also said in the log once a second (for a launcher)."),
    value("PIPELINE_SKIP_MS", "unset", "In play, milliseconds a draw is dropped at most while its graphics pipeline is being made for the first time, instead of the frame waiting for it (unset or 0: the frame waits). Never for compute pipelines, at the menu, or while more than 32 pipelines are being made."),
    value("PIPELINE_WAIT_MS", "unset", "Milliseconds a frame waits at most for a pipeline it draws with for the first time before the draw is dropped once (0 or unset: it waits until the pipeline is made)."),
    value("PIPELINE_WORKERS", "three quarters of the processors, 2 to 24", "How many threads make host pipelines (1 to 24; 1: one driver compile at a time)."),
    off("PIX", Set, "PIX's capture libraries are loaded before the device is made."),
    off("PIXEL_ROUND", One, "On AMD with MATRIX_ROUND=wide, use the same shorter nearest-even conversion in one pixel shader. Only its translation changes."),
    off("PLAIN_SAVES", One, "Saves are written and read unencrypted (a patch of one function of the title, refused on any other build of it)."),
    off("PLAY_PRIORITY", One, "On native Windows after startup compilation, raise the game from Normal to Above normal while its window is in front. Restore Normal when it loses focus. This can give other applications less CPU time."),
    off("PRELOAD", NotZero, "The run only makes the pipelines the lists of earlier runs name, then leaves before any input once the lists and blobs are on disk."),
    value("PRELOAD_FLUSH_S", "120", "With LARP_PRELOAD: the seconds it waits at most for the blob writer before leaving."),
    value("PRIORITY_TRIAL", "off", "With LARP_TITLE_PRIORITY_CAP only. highest caps only highest at normal. below takes highest to below normal, above normal to normal. Time critical and every other priority stay as before."),
    off("PROBE_GRID", One, "Experimental AMD translation for one screen probe shader. Walk the same eight neighboring cells in order. Requires JOIN_EDGES and the standard optimizations. PROBE_JOINS takes precedence."),
    off("PROBE_JOINS", One, "Experimental AMD shader translation. Groups the exits of the screen probe ray activation shader. Requires JOIN_EDGES and the standard optimization passes. Changes only that program's cache key."),
    value("PROMPTS", "the saved setting (auto)", "Overrides the setting for this run: the game's button pictures, chosen at the start: auto (PlayStation symbols with a PlayStation pad connected, key caps with no pad, else the game's own), xbox (the game's own), playstation, or keys (key caps of the keys bound in the settings, LMB and RMB for the mouse)."),
    tuned("RAW_MAX", One, Adapter, "1", "On AMD, use unsigned maximum to check raw address overflow while retaining the address bound. Changes the shader cache key."),
    value("RAW_MOUSE", "the saved setting (on)", "Overrides the setting for this run: 1 or on, in the world the mouse turns the camera directly, by how far it moves (raw input, through a hook of the title's look on the known build), as the right stick in menus and the weapon wheel; 0 or off, as the right stick everywhere."),
    on("RAY_TRACING", Zero, "Host ray tracing on a card of tier 1.1. LARP_RAY_TRACING=0: off for the run, as on a card without it: the title's structures are not built, and the programs that trace rays are not made, their draws and dispatches dropped. For finding faults, not for play: the light of every lamp whose shadow is traced is lost (near surfaces and people go dark). The title's own ray-traced moving shadows switch (F10, rt_dynamic_shadows) turns those off with a whole picture."),
    value("RDNA_FLOAT", "0xf on an AMD card with waves of 32 and 64, 0 elsewhere", "Which of the console's float instructions are written as an RDNA card's own: bits 1 max and min, 2 legacy products, 4 medians, 8 fractions; 0 spells them all out. Part of the shader translations."),
    value("RECORD","unset", "Diagnostics builds: the pass recorder. A list of program hashes (8 or 16 hex digits, :c for constants only): everything their executions read and write is copied on the card."),
    value("RECORD_BACKLOG_MB", "1536", "The pass recorder: the most read-back memory that may wait for its writer, in MB."),
    value("RECORD_CHUNK_MB", "128", "The pass recorder: the size of a read-back chunk of the toggle, in MB."),
    value("RECORD_CONSTANTS", "512", "The pass recorder: the most constant ranges recorded a frame."),
    value("RECORD_COPIES", "64", "The pass recorder: the most texture copies recorded a frame."),
    value("RECORD_CROP", "unset", "The pass recorder: x,y,w,h in fractions of each texture; only that part is copied."),
    value("RECORD_DEPTH", "1", "The pass recorder: 0 leaves depth textures out."),
    value("RECORD_FIRST", "4", "The pass recorder: how many executions of a watched program are recorded in full a frame."),
    off("RECORD_FLASH", One, "The pass recorder: a flash in the presented picture triggers the save of the ring."),
    value("RECORD_POOL_MB", "1024", "The pass recorder: the toggle's pool of read-back buffers, in MB."),
    value("RECORD_RING_MB", "2048", "The pass recorder: the ring's buffer on the card, in MB."),
    value("RECORD_TOGGLE_GB", "40", "The pass recorder: the most one toggled session writes to disk, in GB."),
    value("REFLECTION_QUALITY", "the saved setting", "Experimental reflection quality for this run. Accepts only low. Leave unset for the usual quality."),
    value("REFLEX", "the saved setting", "Overrides the setting for this run: off, on or boost (NVIDIA Reflex; NVIDIA cards)."),
    on("REFLEX_SLEEP", Zero, "With Reflex on, the driver's sleep before each tick. LARP_REFLEX_SLEEP=0: no sleep, the markers stay (frame generation needs them)."),
    value("RELAUNCHED_FROM", "unset", "Set by larp itself in the process it starts again: an inherited handle of the process it replaces. Not for a user to set."),
    value("RESOLUTION", "the saved setting", "Overrides the setting for this run: the output size, one of 3840x2160, 2560x1440, 1920x1080, 1664x936, 1280x720; with LARP_NATIVE_ULTRAWIDE=1 also 3440x1440, 5120x1440 or 3840x1200."),
    value("RT_POSITIONS_MB", "512", "The size of the ray tracing positions pool, in MiB (1 to 4095)."),
    off("RT_WHOLE", Set, "Ray tracing's buffers are made whole, not reserved and mapped piece by piece, whatever the device has (for a frame capture)."),
    off("RX_7900_XT_TUNING", One, "Try the RX 7900 XTX optimizations on a 20 GB RX 7900 XT. Requires wave sizes 32 and 64 and byte-offset views. Driver and memory checks still apply. May rebuild shaders. Paused by Compatibility mode."),
    off("SCALAR_HOT", One, "Experimental AMD shader translation for three lighting compute programs. Shares address bounds and groups adjacent scalar reads from raw views, as SCALAR_LOADS does, in those programs alone; the final gather only with LEGACY_NONZERO too. Requires the standard AMD float forms, 64-lane waves and optimizations. Ignored under SCALAR_LOADS. Changes only those programs' cache keys."),
    off("SCALAR_LOADS", One, "Experimental shader translation. Shares address bounds and groups adjacent scalar reads from raw views. Changing this setting recompiles shaders."),
    value("SCATTER_UPLOADS", "off", "Experimental. Batch disjoint small fed-heap uploads with a shader on a dedicated compute or direct upload queue. Requires copy batching. Unset keeps the copy queue."),
    value("SDL_PATH", "the program's folder", "The folder SDL3.dll is loaded from, for pads XInput does not see."),
    value("SHADER_LOOP_LIMIT", "1048576", "Diagnostics builds: the most times a translated loop runs per entry (decimal or 0x hex, at least 1). Part of the shader translations."),
    value("SHADER_NAMES", "unset", "A file of lines hash<TAB>name: the names programs carry in the card's time sums and in marks."),
    value("SHADER_OPT", "every pass", "Which clean-up passes run over a translated shader: 0 none, or a number of bits (1 dead code, 2 constants, 4, 8, 16, 32, 64). Part of the shader translations."),
    value("SHADER_REPLACE", "shader-replace beside the program", "The folder of the compiled replacement shaders."),
    value("SHADER_SAVE", "unset", "Each shader is written to this folder as the title gave it and as translated, by its hash."),
    value("SHARPENING", "the saved setting", "Overrides the setting for this run: off, or 0.1 to 1, the sharpening of the upscaled picture."),
    value("SIZE_HANDLE", "1 on an RX 9000 card, 0 elsewhere", "1 or 0: a buffer the program measures is measured through a handle of its own, marked non-uniform (AMD's RDNA 4 compiler faults when the size query shares the loads' handle; gamingwithhomie/larp d5656ef). Part of the shader translations."),
    value("SKIP_BINK", "unset", "1: the title's movies that do not loop (logos, intros) are put on their last frame before the first is shown; all: those that loop too (menu backgrounds, which then stay dark)."),
    off("SKIP_EMPTY_LISTS", One, "Experimental. Omit state-only title command lists from GPU execution, keeping their submission and signals. Card times alone count eligible lists. Markers force counting only."),
    off("SKIP_INTRO", One, "Only the intro movie is skipped, straight to the menu."),
    value("SKIP_MESH", "unset", "Opt-in, read at the start of a run and never set by larp: a list of 16-digit mesh shader hashes; the pipelines with one of them as their mesh shader are left out too, on top of SKIP_PIPELINES and its default (a hash is matched at the mesh stage only, never as a pixel shader). What they draw is missing while it is set."),
    value("SKIP_PIPELINES", "06a8af4c912176a2 on an RX 7000 or RX 9000 card, none elsewhere", "A list of 16-digit shader hashes: the draws and dispatches of pipelines with these shaders are left out (on an RX 7000 or RX 9000 card, 06a8af4c912176a2 by default: AMD's driver hangs or crashes on it in a zoom-in in story missions; any value that is not a hash, such as none, draws it)."),
    off("SPLIT_READINESS", One, "Experimental. Recheck buffer and texture views independently. Leave off when checking for surfaces that blink or change texture."),
    value("SPLIT_UNREAD", "auto", "Split indirect dispatches without a known group bound above four million internal render pixels with DLSS, FSR or XeSS. 1 forces the large-render path even with the built-in upscaler. 0 restores the original two-part path for known oversized dispatches only."),
    value("STACKS", "unset", "Diagnostics builds: a list of seconds from the start; every thread's stack is printed at each."),
    off("STACKS_AT_KILL", One, "When the title's watchdog ends the process, every other thread's stack is written first, to name what the frame loop was stuck in."),
    value("STALL_S", "20", "The seconds without a new frame after which a stall is reported (0: never)."),
    off("STATE_CACHE", Asked, "The title's topology, viewports, scissors, blend factor, stencil reference and depth bounds are not recorded again when equal to what the host list holds (forgotten at a list reset, a cut and whatever else records into the list)."),
    value("STEER_EASE", "the saved setting", "Overrides the setting for this run: the milliseconds a steering key takes from the centre to full lock in a vehicle (back in half), 0 or off at once, up to 2000."),
    off("STREAMED_FINAL_CHECK", One, "Diagnostics builds: each final range of the streamed chunks is checksummed at its first copy and again whenever a copy of it is passed over."),
    off("STRETCH", One, "The 16:9 picture is stretched to fill a window that is not 16:9 (distorted, not native: see NATIVE_ULTRAWIDE); unset, it keeps its shape between black bars."),
    value("SUBRENDER_WORKERS", "8", "How many recording threads the title runs (5, the title's own, to 8)."),
    value("SUN_SHADOW_QUALITY", "the saved setting", "Experimental sun shadows for this run. Accepts only low. Leave unset for the usual quality."),
    tuned("TABLE_OFFSETS", One, Adapter, "1", "Omit a redundant byte limit for three bounded descriptor lookups. Keeps slot and view limits. Changes the shader cache key."),
    value("TEXTURE_DETAIL", "the saved setting", "Overrides the setting for this run: full, 1 level down or 2 levels down for streamed textures."),
    value("TEXTURE_RESERVE", "off", "Use report to count recurring committed texture requests and their CPU time. Use 1 to prepare unused, identical textures on a worker when the card has room. An experiment, at most eight spares."),
    off("TEXTURE_STRIP", One, "Place repeated 256 by 1 RGBA32 float textures in fresh slots of zeroed heaps. Experimental, up to 64 MiB. Use committed textures on any failure."),
    value("THROTTLE_EASE", "the saved setting", "Overrides the setting for this run: the milliseconds the throttle key takes from none to full throttle in a vehicle, and as long back, so tapping it holds the throttle part-way; 0 or off at once, up to 2000."),
    off("TILE_LOOPS", One, "Experimental AMD shader compilation. Keep three loops compact in one tiled compute program. May change that program's cache key."),
    on("TITLE_PRIORITIES", Zero, "The title's idle and lowest threads run at below normal priority. LARP_TITLE_PRIORITIES=0: as the title sets them."),
    tuned("TITLE_PRIORITY_CAP", Asked, Runtime, "1", "The title's above-normal and highest threads run at normal priority; time critical stays. Named in LARP_AB, the priorities of every thread the title gave one are capped or given back within half a second of a phase's turn."),
    on("TITLE_WATCHDOG", Zero, "The title's own watchdog, which ends the process when frames have stood for 30 seconds. LARP_TITLE_WATCHDOG=0: it is told to quit, so a real hang stays a hang instead of ending."),
    off("TRACY_FINE", One, "Builds with the tracy feature: the fine zones are gathered too."),
    value("TRACY_WAIT", "unset", "Builds with the tracy feature: the program waits this many seconds at its start for a profiler to connect."),
    value("TRANSLATE_HASHES", "unset", "larp translate with LARP_TRANSLATE_RUN_PATH: one line per container (hash, stage, DXIL hash) written to this file."),
    value("TRANSLATE_ONLY", "unset", "larp translate: a list of container hashes; only these are translated."),
    off("TRANSLATE_RUN_PATH", One, "larp translate: only what a run's translation, with its second tries, makes of each container; the programs a run drops are tallied by reason."),
    value("UAV_LAYOUT", "unset", "console: a 2D unordered-access texture of layout 0 (neither a depth nor a render target) takes the console library's layout: multisampled, or its first level's one slice over 64 KiB, the 64 KiB render swizzle; else the 4 KiB standard swizzle with rotated banks. Unset: the 4 KiB standard swizzle. Each such texture made is counted and the first ones said either way."),
    value("UPLOAD_REFILL", "off", "Use report to count redundant texture upload arenas. Use 1 to let one worker replenish the arena while others recheck for space. Direct uploads larger than 8 MiB stay independent."),
    value("UPSCALER", "the saved setting", "Overrides the setting for this run: off (the title's own upscaler, unhooked), dlss, fsr or xess."),
    value("UPSCALER_SCALE", "the saved setting", "Overrides the setting for this run: quality, balanced, performance or ultra performance, or a part of the output size from 0.33 to 1: the render size while DLSS, FSR or XeSS upscales."),
    value("VEHICLE_AUTO_CENTER", "the saved setting (auto)", "Overrides the setting for this run: auto, in a vehicle the camera turns back behind it only once the raw mouse has been still for 1.5 s; off, never (it stays where the player leaves it); on, as the title does it. Through a hook of the follow camera on the known build."),
    value("VIEW_LIMIT", "unset", "larp translate: translate as on a host whose view heap is capped at this null slot."),
    value("VOICE_LOG", "unset", "Diagnostics builds: every this many ms, a line per enabled voice with the samples decoded into its ring and taken from it by the title since it was enabled (and the Opus decoder's positions)."),
    value("VOLUMETRIC_LIGHTING", "the saved setting", "Experimental volumetric lighting quality for this run. Accepts only low. Leave unset for the usual quality."),
    off("WARP", One, "larp translate --pipelines: the software adapter makes the pipelines, not the card."),
    value("WATCH_PICKS", "unset", "Diagnostics builds: <hash>:u<n>:s<slot>+<dword>:<offsets>[:..]: the views one program picks from the heap are watched and logged."),
    off("WCHEAP_FINAL_CHECK", One, "Diagnostics builds: each final range of the write-combined heap is checksummed at its first copy and again whenever a copy of it is passed over."),
    value("WINE_NO_SPARSE", "on under Wine, off elsewhere", "1 or 0: whether the title's large buffers are whole host buffers instead of sparse ones (sparse binding under vkd3d has taken the whole PC down on some drivers)."),
    value("WORKER_STACK_MB", "64 under Wine, the system's elsewhere", "The stack of each thread that makes pipelines, in MiB (0: the system's). Reserved, not committed."),
    off("WRITERS", One, "Diagnostics builds: who writes write-watched title memory is named (read-only blocks and faults). A run with it says nothing about frame time."),
    value("XESS_JITTER", "the title's", "negate: XeSS is given the title's jitter flipped, for a picture that crawls or shimmers under XeSS."),
    value("XESS_PATH", r"xess\ beside larp.exe, else larp.exe's folder, the first with libxess.dll", "The folder of Intel's libxess.dll, and of libxess_fg.dll and libxell.dll for XeSS frame generation; with none found, XeSS is not there."),
    value("XMA_DUMP", "unset", "Diagnostics builds: a folder; the context words (<n>-<index>.ctx) and first input buffer (.xma) of the first 32 voices enabled are saved there, to test the decoder outside the title."),
    off("XMA_FLUSH_TAIL", NotZero, "A voice whose XMA input runs out plays its overlap tail, windowed to nothing, rather than keeping it for a context that may go on from it (a title that writes over the overlap buffer never picks a kept tail up, so the voice ends on a cut)."),
    value("XMA_PRIORITY", "1", "-2 to 2: the XMA decoder thread's priority (1: above normal, so the layer's helper and submission threads don't starve it and the audio doesn't lag or stutter; 0 keeps it out of everything's way)."),
    value("XMA_REFERENCE", "unset", "Tests (an ignored one): a folder holding mono and stereo .xmadata files with a reference decode of each (.ref, 16-bit PCM), compared with larp's decoder."),
    off("XMA_STRADDLE", NotZero, "An XMA frame that begins near the end of one input buffer and goes on in the other is decoded from the two together, rather than dropped (a frame of silence and a jump at that seam)."),
    value("XMA_STREAMS", "unset", "Tests (an ignored one): a folder of saved input buffers (.xma with their .ctx context words), walked and decoded frame by frame."),
];

/// What is known of the variable `name` (with or without `LARP_`).
pub(crate) fn about(name: &str) -> Option<&'static About> {
    let name = name.strip_prefix("LARP_").unwrap_or(name);
    SWITCHES
        .binary_search_by_key(&name, |(n, _)| n)
        .ok()
        .map(|at| &SWITCHES[at].1)
}

/// Whether `name` is a switch `LARP_AB` can turn while the title runs.
#[cfg_attr(not(any(test, feature = "diagnostics")), allow(dead_code))] // (the A/B's question)
pub(crate) fn changes(name: &str) -> bool {
    about(name).is_some_and(|a| matches!(a.reads, Reads::Asked | Reads::AskedOn))
}

/// Every variable the catalog knows, in name order and without `LARP_`: what
/// the start-of-run configuration line says of each.
pub(crate) fn all() -> impl Iterator<Item = (&'static str, &'static About)> {
    SWITCHES.iter().map(|(name, about)| (*name, about))
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};
    use std::path::{Path, PathBuf};

    use super::*;

    #[test]
    fn names_are_found_with_and_without_the_prefix_and_stand_in_order() {
        for pair in SWITCHES.windows(2) {
            assert!(
                pair[0].0 < pair[1].0,
                "{} stands before {}",
                pair[0].0,
                pair[1].0
            );
        }
        assert!(
            about("LARP_TITLE_PRIORITY_CAP").is_some() && about("TITLE_PRIORITY_CAP").is_some()
        );
        assert!(about("LARP_NONE_SUCH").is_none());
        assert!(changes("LARP_AB_NOOP") && changes("TITLE_PRIORITY_CAP"));
        assert!(!changes("LARP_ONE_QUEUE") && !changes("LARP_NONE_SUCH"));
    }

    #[test]
    fn every_entry_says_what_it_does_and_its_default() {
        for (name, about) in SWITCHES {
            assert!(
                !about.text.is_empty() && about.text.ends_with('.'),
                "{name}"
            );
            assert!(
                !about.text.contains('\n') && !about.default.is_empty(),
                "{name}"
            );
            if let Some((_, value)) = about.tuning {
                assert_eq!(about.default, "auto", "{name}");
                assert!(!value.is_empty());
                if about.reads != Reads::Value {
                    assert!(matches!(about.reads, Reads::One | Reads::Asked), "{name}");
                    assert_eq!(value, "1", "{name}");
                }
                continue;
            }
            match about.reads {
                Reads::Value => {}
                // A switch is on or off.
                _ => assert!(
                    matches!(about.default, "on" | "off"),
                    "{name}: {}",
                    about.default
                ),
            }
            // What is on by default is read so, and the other way round.
            match about.reads {
                Reads::AskedOn | Reads::Zero => assert_eq!(about.default, "on", "{name}"),
                Reads::Asked | Reads::One | Reads::NotZero | Reads::Set => {
                    assert_eq!(about.default, "off", "{name}")
                }
                Reads::Value => {}
            }
        }
    }

    #[test]
    fn presentation_and_memory_defaults_allow_zero_to_opt_out() {
        for name in ["ALIAS_SYNC", "FG_HUDLESS_LAYOUT", "FG_PRESENT_QUEUE", "GEOMETRY_WHOLE"] {
            let entry = about(name).unwrap();
            assert_eq!(entry.default, "on", "{name}");
            assert_eq!(entry.reads, Reads::Zero, "{name}");
        }
    }

    #[test]
    fn new_experiments_remain_explicit() {
        for name in ["LEGACY_NONZERO", "MESH_STATS", "PIXEL_ROUND", "PLAY_PRIORITY", "PROBE_GRID", "SCALAR_HOT", "TILE_LOOPS"] {
            let about = about(name).unwrap();
            assert_eq!(about.reads, Reads::One, "{name}");
            assert_eq!(about.default, "off", "{name}");
            assert_eq!(about.tuning, None, "{name}");
        }
        let load = about("LOAD_SLAB").unwrap();
        assert_eq!(load.reads, Reads::Value);
        assert_eq!(load.default, "off");
        assert_eq!(load.tuning, None);
        let blend = about("PIPELINE_BLEND").unwrap();
        assert_eq!(blend.reads, Reads::Value);
        assert_eq!(blend.default, "auto");
        assert_eq!(blend.tuning, Some((Adapter, "wide")));
        assert_eq!(about("MATRIX_ROUND").unwrap().tuning, Some((Adapter, "wide")));
    }

    /// The files of the port itself, which name switches that are not ones
    /// (their tests' and examples').
    const OWN: [&str; 4] = ["ab.rs", "catalog.rs", "configline.rs", "switch.rs"];

    /// Every `.rs` file of the workspace's crates and programs but [`OWN`].
    fn sources() -> Vec<PathBuf> {
        fn walk(dir: &Path, found: &mut Vec<PathBuf>) {
            for entry in std::fs::read_dir(dir).unwrap().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    walk(&path, found);
                } else if path.extension().is_some_and(|e| e == "rs")
                    && !(path.parent().is_some_and(|p| p.ends_with("larp-gpu/src"))
                        && OWN
                            .iter()
                            .any(|own| path.file_name().is_some_and(|f| f == *own)))
                {
                    found.push(path);
                }
            }
        }
        let workspace = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..");
        let mut found = Vec::new();
        for part in ["crates", "apps"] {
            walk(&workspace.join(part), &mut found);
        }
        assert!(
            found.len() > 100,
            "the workspace's sources: {} files",
            found.len()
        );
        found
    }

    /// The names after `LARP_` in `text`: capitals, digits and underscores.
    fn names(text: &str) -> impl Iterator<Item = &str> {
        text.match_indices("LARP_").filter_map(move |(at, _)| {
            // (`XLARP_Y` is not one.)
            if text[..at]
                .chars()
                .next_back()
                .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_')
            {
                return None;
            }
            let rest = &text[at + 5..];
            let end = rest
                .find(|c: char| !(c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_'))
                .unwrap_or(rest.len());
            let name = rest[..end].trim_end_matches('_');
            (!name.is_empty()).then_some(name)
        })
    }

    #[test]
    fn names_are_cut_out_of_text() {
        let text =
            r#"var("LARP_A_1") `LARP_B=1`; LARP_C. LARP_... XLARP_D LARP_e larp_f (LARP_G_)"#;
        assert_eq!(names(text).collect::<Vec<_>>(), ["A_1", "B", "C", "G"]);
    }

    /// Every `LARP_` name in the workspace's sources, in code or in a
    /// comment, has its entry; and every entry is a name the sources hold.
    #[test]
    fn every_name_in_the_source_is_in_the_catalog() {
        let mut found: BTreeMap<String, PathBuf> = BTreeMap::new();
        for path in sources() {
            let text = std::fs::read_to_string(&path).unwrap();
            for name in names(&text) {
                found.entry(name.to_owned()).or_insert_with(|| path.clone());
            }
        }
        let missing: Vec<String> = found
            .iter()
            .filter(|(name, _)| about(name).is_none())
            .map(|(name, path)| format!("LARP_{name} ({})", path.display()))
            .collect();
        assert!(missing.is_empty(), "not in the catalog: {missing:?}");
        // The port's own three are named in its own files, which are not read here.
        let own: BTreeSet<&str> = ["AB", "AB_NOOP", "CONFIG_LINE"].into();
        let gone: Vec<&str> = SWITCHES
            .iter()
            .map(|(name, _)| *name)
            .filter(|name| !found.contains_key(*name) && !own.contains(name))
            .collect();
        assert!(gone.is_empty(), "in the catalog, in no source: {gone:?}");
    }

    /// The switches asked through `asked!` and `asked_on!` anywhere in the
    /// workspace are the ones the catalog says `LARP_AB` can turn, with the
    /// default the macro gives them.
    #[test]
    fn the_switches_that_change_are_the_ones_asked_where_they_act() {
        let mut asked: BTreeMap<String, Reads> = BTreeMap::new();
        for path in sources() {
            let text = std::fs::read_to_string(&path).unwrap();
            for (call, reads) in [
                ("asked!(\"LARP_", Reads::Asked),
                ("asked_on!(\"LARP_", Reads::AskedOn),
            ] {
                for (at, _) in text.match_indices(call) {
                    let rest = &text[at + call.len()..];
                    let name = &rest[..rest.find('"').unwrap()];
                    let was = asked.insert(name.to_owned(), reads);
                    assert!(
                        was.is_none_or(|was| was == reads),
                        "LARP_{name} is asked both ways"
                    );
                }
            }
        }
        // `LARP_AB_NOOP` is asked in `switch.rs`, one of the files left out.
        asked.insert("AB_NOOP".to_owned(), Reads::Asked);
        let said: BTreeMap<String, Reads> = SWITCHES
            .iter()
            .filter(|(_, about)| matches!(about.reads, Reads::Asked | Reads::AskedOn))
            .map(|(name, about)| ((*name).to_owned(), about.reads))
            .collect();
        assert_eq!(asked, said);
    }
}
