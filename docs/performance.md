# Frame pacing diagnostics

Start with benchmarks and diagnostics off. Use **Settings → Advanced → Extra
switches** for individual tests, then remove the override. The launcher retains
your entries across runs. Leave Compatibility mode off when testing overrides.

The engine uses automatic thread scheduling, upload staging and buffer-view
lookups. It also checks the actual rendering adapter, driver and supported
features for shader and pipeline optimizations. The automatic GPU path currently
targets the 24 GiB Radeon RX 7900 XTX (1002:744c) with driver 32.0.32029.2010, wave sizes 32 and 64,
and byte-offset views. Native half arithmetic also requires device support.
Preallocating extra upload heaps and pooling small copies on this path require
at least 4 GiB of available physical RAM at device startup. Existing memory
budgets and allocation fallbacks still apply.

Use `LARP_COMPATIBILITY=1` with the command-line engine to return to the
previous paths. In the launcher use **Compatibility mode**. Both suppress the
automatic options, their manual overrides and the separate texture-readiness
experiment. Resolution, upscaling and the frame cap stay independent.
The startup log lists options with automatic defaults. The device log reports
whether adapter and spare heap defaults apply.

## RX 7900 XT optimizations

On a PC with a **20 GB Radeon RX 7900 XT**, open **Settings → Advanced**
and turn on **RX 7900 XT optimizations** under **Performance**. The switch
is experimental and off by default. The launcher saves your choice.
Compatibility mode pauses it. If the picture changes unexpectedly or the
game becomes unstable, turn the switch off and launch again.

The engine checks the card actually rendering the game. The switch has no
effect on an XTX, a GRE or another model. It requires AMD device 744c with
20 GiB of dedicated memory (within 512 MiB), wave sizes 32 and 64, and
byte-offset views. The launcher sends `LARP_RX_7900_XT_TUNING=1` for this
choice. Use the same variable for a direct engine launch. Existing overrides
for individual performance options still take priority.

The XT uses the same shader, pipeline and memory defaults as the XTX when
eligible. It keeps the wider arithmetic for one matrix shader unless the
driver is 32.0.32029.2010 and supports native 16-bit operations. Spare
upload heaps and pooled copies still require 4 GiB of available system
memory at startup. The switch leaves the normal texture checks, graphics
quality, frame cap and frame generation settings alone.

Look for `xt_requested=true` and `xt_active=true` on the performance line
in the session log. `spare_heaps` reports memory eligibility. The separate
native binary16 line reports whether that arithmetic was enabled.
Changing the switch may recompile shaders. Keep your cache, let compilation
finish and compare the same route with the same graphics settings after
loading. Check for missing objects, flicker and pauses as well as frame rate.

## Individual tests

- **Isolate a hitch.** Set `LARP_HITCH_MS=50` and compare slow frames with
  ordinary frames on the same route. For bursts of 64 KiB buffers, compare
  `LARP_COPY_SLAB=off` with `LARP_COPY_SLAB=card` (uploaded copies) and then
  `LARP_COPY_SLAB=mapped` (mirrored copies). Use `both` to try both pools
  together. In `hitch buffers`, compare the presenting thread's time and
  the time with any creation in progress. Work on other threads can overlap.
  The same hitch line reports time waiting for the write-combined heap
  lock and time committing or releasing pages in nanoseconds. Commit sizes
  count successful page ranges. Shared pages can be counted more than once.
- **Check texture uploads.** `LARP_UPLOAD_REFILL=report` counts 32 MiB
  upload arenas that workers create but never use. Compare with
  `LARP_UPLOAD_REFILL=1`, which lets one worker replace the shared arena
  while others wait and recheck for space. Keep `LARP_HEAP_AHEAD` fixed.
  Check both the redundant count and the longest wait.
- **Check texture stability.** By default the renderer rechecks both
  buffer and texture views when either kind needs a refresh.
  `LARP_SPLIT_READINESS=1` rechecks the two independently. Test it on its
  own, with the usual upload behavior and quality settings. If surfaces
  disappear, flash or change texture, leave it off.
- **Check repeated texture creation.** `LARP_TEXTURE_RESERVE=report` counts
  identical committed textures requested on at least three nearby frames
  and the CPU time their creation took. `LARP_TEXTURE_RESERVE=1` lets a
  worker prepare fresh textures with precisely those descriptions. Up to
  eight unused textures can wait, each at most 8 MiB by the device's size
  estimate. This never recycles a used texture. Compare the number taken
  with the number prepared, the CPU time and the frame-time tails. A worker
  may contend with other driver calls. Both modes are off by default.
- **Check command list creation.** `LARP_LIST_BUDGET_POOL=1` gives each
  256-byte indirect budget buffer a fresh 64 KiB slot. The separate card
  and mapped pools can each retain up to 64 MiB. Test this independently
  of the copy pools.
- **Try thread scheduling separately.** `LARP_TITLE_PRIORITY_CAP=1` is the new default. It brings
  the title's above-normal and highest priorities down to normal. Time
  critical threads keep their priority. Use the same game build, camera
  route and picture settings. Compare long frames in busy scenes and
  check sound and input. Use `LARP_TITLE_PRIORITY_CAP=0` to test the original priorities.
- **Watch memory over time.** `LARP_HEAP_STATS=1` samples texture pools
  every 30 seconds. Compare headroom, the largest free range and completed
  refills. The walk can briefly delay allocations. The separate `copy slabs`
  line reports live and retained bytes. A single buffer can pin a 16 MiB
  heap. The copy pools are capped at 256 MiB on the card and 128 MiB
  in mapped memory.
- **Measure steady frame time.** Keep output resolution, frame cap and cache
  state fixed, with frame generation off. `LARP_FRAME_SAMPLES=1` logs
  present intervals in order, in microseconds, every five seconds.
  `frame totals` gives the whole counts of recorded draws, dropped draws
  or dispatches, dropped indirect executions and exhausted list budgets
  since the previous report. An occasional missing draw can round to zero
  on the normal per-frame line. Counts can cross a reporting boundary.
  Pool the samples for the part of the route being measured before computing
  percentiles. The last incomplete reporting window is omitted.
  Keep the same upscaler, actual render dimensions, temporal filtering,
  sharpening, reflections, geometry, shadows, lighting and texture detail.
  Leave the quality overrides unset and confirm the same settings were
  applied. Check that no draws or indirect executions were dropped.
  Compare the same scene in motion as well as stationary frames.
- **Inspect image quality separately.** Set `LARP_CAPTURE` to a folder,
  `LARP_CAPTURE_FULL=1` and `LARP_CAPTURE_FRAMES=24` for a short sequence
  at output resolution. Create a file named `now` in the folder to
  trigger it. Use a release build without diagnostics for this check.
  The PNGs show the layer's 8-bit output. Capturing can stall the renderer
  and take considerable disk space. Keep captures out of FPS comparisons.
- **Locate gaps in the frame.**
  In a separate run, `LARP_CARD_TIMES=1` prints the effective workload
  at first apply. `GPU phases` groups the same timestamps by the title's
  recording phase when available. Work outside a named phase is unscoped.
  `frame threads` associates OS thread IDs with draws, submissions,
  presents, frame event waits and yields. User and kernel times cover
  everything the thread did. Submission wall time includes waits and
  can overlap CPU work on other threads.
  `GPU groups` covers all timed work, including operations outside the
  heaviest 40. The upscaling total includes sharpening. Ray-tracing marks
  distinguish input preparation, copies, full builds and updates. Read each
  queue separately because they can overlap. `GPU gaps` splits time between
  lists into time before the title requested work, time from request to
  submission, time after submission and gaps inside a submission. Work
  without a matching request and missing clock readings have separate
  counts. The split uses the CPU time at the queue clock reading. A wait
  ahead of a submission can have finished before the gap.
  `GPU unsent` subdivides the same time before submission. For immediate
  work it separates the time up to the last list closing, time from then
  to the title's request and time preparing it. Held batches and the
  present copy have separate rows of timings. A gap can include unrelated
  work or waits on another thread.
  `GPU cross-queue waits` counts graphics and compute fence waits by
  reason. A count alone cannot tell how long the queue stalled.
  The `write locks` lines compare whole upload requests with
  lock ranges before batching. Bytes outside a lock may also have changed.
  With both timing switches on, `hitch activity` shows the longest stretch
  without a draw, dispatch or submission and the milliseconds in which
  buffers, uploads or memory operations finished. It keeps up to 2,047
  whole milliseconds at the end of each hitch. Events can come from any
  thread. A quiet interval can include other CPU work.
- **Try the shader optimizations.** `LARP_SCALAR_LOADS=1` shares the address
  bound for scalar reads of raw buffers and packs up to four adjacent
  dwords at fixed offsets. It leaves the screen probe ray activation shader
  alone because the change increased its spills on RDNA 3.
  `LARP_PROBE_JOINS=1` targets that shader separately. It groups branches
  that lead to the same result. This requires the RDNA float path and
  the default cleanup passes with edge joining on. Both switches default
  to off. Changing the scalar read switch can trigger a full shader rebuild.
  Changing only the probe switch on the same build changes the cache key
  for one program. Keep both fixed during a comparison of picture settings.
  Compare warm runs and check indirect lighting, shadows and reflections
  in motion.

At 60 FPS each frame has 16.67 ms. With hitch logging enabled, the
`present intervals` line reports p99, p99.9, consecutive misses and pauses
of 50 ms or longer. It separates the first 30 seconds from later frames.
Later menus and loads still count. Compare the same sections of active play
and confirm improvements with detailed logging off.

## Optional checks in 0.6.5

Start with these switches off. Try one at a time in **Settings → Advanced →
Extra switches**, restart and repeat the same scene. Remove the line after
testing. Graphics checks can change performance or leave objects or lights
missing. They are diagnostic options, and a successful run alone cannot
identify the cause of a crash.

| Switch | What it does |
| --- | --- |
| `LARP_MESH_STRICT_LIMITS=1` | Skip draws when a translated mesh shader exceeds 32 KiB of output or 28 KiB of group-shared memory. Changing this can recompile mesh shaders. |
| `LARP_SKIP_MESH=9bfc2a16c35cb95b` | Skip pipelines using the specified mesh shader. The existing automatic AMD exclusions still apply. |
| `LARP_INDIRECT_CLAMP=1` | Add a check for indirect work in five specific lighting programs. |
| `LARP_KEYS_TRACE=1` | Log seat and keyboard layout changes, including whether the character changed. Key presses, button and stick values and character identifiers are excluded. |

A GPU removal report distinguishes missing progress counters from a zero
count. A queued pipeline may have been waiting to run. The last recorded
frame-generation transition is a timing clue and does not establish a cause.
When reporting a problem, include the affected session, the last action
before it happened and whether you can repeat it with **Safe launch**.
