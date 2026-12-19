# larp

A modified version of [VIctory](https://github.com/Marvisak/VIctory), a
compatibility layer that runs an Xbox Series title natively on Windows from
files the user supplies.

**This repository contains no game files, code or assets.** You need your own
copy of the game. It is not affiliated with or endorsed by the game's
developer or publisher.

## Playing with LARPSLOP 0.7.3

Extract the entire ZIP into a writable folder, open `larpslop.exe`, choose
your game folder on the first start and press **Play**. The launcher
checks requirements in the background and shows any missing steps here.
Tuning and upscaling are automatic by default.

Adjust the picture in **Settings → Display**. Open **Advanced graphics**
there for the upscaler, texture detail and other fine adjustments.
**Settings → Controls** has key bindings and **Advanced controls**.
Use **Ctrl+F** in Settings to find an option, including ones in closed sections.

**Keep your cache when updating.** The shader translator and replacement
shaders are unchanged from 0.7.2. A new cache folder, a driver change or an unfinished
first run can still mean more compilation. Leave the launcher open until
the game is ready.

### New in 0.7.3

#### FSR Hybrid 4× on AMD (experimental)

Fast camera turns can leave trails or double outlines around characters and
moving objects. We’re still working on image quality. If you see these
artifacts, set **Settings → Display → Frame generation** to **2×** for
standard FSR frame generation.

To try **4×**, enable an upscaler and choose **FSR Hybrid** under
**Settings → Display → Advanced graphics → Frame generator**. Return to
**Display** and set **Frame generation** to **4×** before starting.

Hybrid adds two generated frames around the FSR midpoint. It uses more
video memory and can increase input delay. If Hybrid setup fails, the
engine falls back to standard FSR **2×** when available. The last sample
in **Log** counts present calls. Your display may show fewer frames.

#### Launcher and controls

- **Focus mode** — Assign a key in Controls for either keyboard layout.
  Existing bindings stay intact. The new action presses both sticks together.
- **Player data** — In **Settings → Game**, select **Copy and switch** to
  copy saves, settings, backups and logs to another drive. The launcher
  verifies the copy before switching. Browser data starts fresh there.
  Keep the original until you have checked your saves. Caches move separately
  under **Settings → Advanced → Caches**.
- **Text size** — Enlarge text in Settings, the log and dialogs under
  **Settings → Game**. The launcher also improves keyboard navigation,
  screen reader support and layout on smaller screens.
- **Log** — Check which frame generator ran and see game FPS separately
  from present calls.

### New in 0.7.2

- The home screen puts **Play** first. Hardware checks run in the background
  and show a fix when a requirement is missing. View your hardware under
  **Settings → Advanced → System information**.
- Settings now fills the launcher window. Use the arrow keys to move between
  tabs. Click a value for the full list or use the arrows beside it to
  step through the available choices.
- In **Settings → Display**, open **Graphics preset** for a suggestion
  based on your PC. Applying a preset is optional.
- Find **Caches**, **Troubleshooting** and **Extra switches** in
  **Settings → Advanced**.

### New in 0.7.1

FSR 2× frame generation uses a separate presentation queue when enabled at
startup. The update also adjusted texture handling during interface capture,
ordered access to shared texture memory and enabled whole geometry buffers.
See the [0.7.1 notes](docs/release-0.7.1.md) for memory use and individual
overrides.

### New in 0.7.0

- **Speed-ups** (Settings → Advanced, on by default): faster shaders for
  screen probes, tiled lighting and the final lighting gather, and a higher
  game priority while its window is in front. On the tested RX 7900 XTX
  (4K output, FSR 4 Quality) the frame rate went from about 39–40 to 42–44
  fps in the test scenes, and frames slower than 33 ms mostly disappeared.
  The picture stays the same. Only AMD cards get the shader part. Turn it off if
  you see glitches or crashes. Compatibility mode and Safe start pause it.
- **XeSS frame generation** (experimental): in Settings → Display, turn on
  **Frame generation** and choose **XeSS** under **Advanced graphics →
  Frame generator**. A choice made in F10 applies at the next start.
  It can be combined with FSR 4, DLSS or XeSS upscaling. It generates 2× on AMD and NVIDIA cards and up to 4× on Intel Arc, and
  uses Intel's XeLL for latency. It has not been tested on hardware yet. If
  the screen stays black or the game crashes, switch the frame generator
  back to Automatic.

### Also in 0.6.5

- **Settings → Display** offers Performance (936p), Balanced (1080p) and
  Quality (1440p) presets. Each starts with automatic upscaling, a 30 fps
  cap, 16:9 output, frame generation off and moving shadows off. Save your
  current choices in **Settings → Advanced → Settings profiles** before
  trying a preset.
- In **Advanced graphics**, choose **FSR** under Upscaler and **FSR 4**
  under FSR version to request a 4.x upscaler. Check **Log** for the version the runtime actually used.
  Standard FSR frame generation adds one midpoint for 2×.
- With the PC keyboard layout, open the map on foot or in a vehicle.
  Pan with **WASD**, zoom with the mouse wheel, recenter with **Shift**
  and move to the next tab with **Q**. Closing the map restores your
  previous controls. Change these keys in **Settings → Controls → Map
  and pause menu** or **F10 → Keys**.
- **Native ultrawide** is experimental. With the Series X profile and a
  supported game build, turn it on and choose 3440×1440, 5120×1440 or
  3840×1200. Use FSR, DLSS or XeSS. Menus and the HUD stay centered at 16:9.
  Unsupported output keeps its usual proportions.
- **Settings → Game → Automatic backups** can keep 3, 5 or 10 recent
  backups before play or update installation. This starts off. Choose
  **Saves → Manage** to restore one. Manual ZIP backups stay separate.
- **Settings → Advanced → Caches → Cache folder → Move** copies the pipeline, shader
  and stream caches to an empty folder. Leave room for a second copy.
  **Change folder** leaves existing files where they are.
- **Settings → Advanced → Safe start** skips troubleshooting settings,
  extra switches and custom compilation choices for one run while
  keeping your picture settings and saves.
- **Log → Compare sessions** compares two to four finished runs. After a
  crash, open **What happened and what to try** for steps and export options.
  Review logs before sharing them.

### Compatibility and compilation

**Settings → Advanced → Caches → Keep playing while compiling** is on by default
to reduce pauses during play. New objects may appear up to 1.5 seconds late
while their shaders compile. Turn it off to wait for them. The launcher
keeps any choice you saved in a previous version.

On a **20 GB Radeon RX 7900 XT**, open **Settings → Advanced** and turn on
**RX 7900 XT optimizations** to try the XTX shader and memory optimizations.
This experimental switch is off by default. It leaves your graphics settings
alone. Changing it may rebuild shaders on the next launch. If you see glitches
or crashes, turn it off. Compatibility mode pauses it without losing your choice.
See the [hardware checks and testing tips](https://github.com/wizard369op/wizardslop/blob/larpslop-0.6.5/docs/performance.md#rx-7900-xt-optimizations).

If surfaces flash, textures change unexpectedly or the game crashes, close
the game, turn on **Settings → Advanced → Compatibility mode** and try the
same scene again. This restores the earlier performance paths and pauses
their overrides. Switching modes can trigger a shader rebuild. Turn the
switch off to restore automatic tuning and your saved overrides.

**Extra switches** is optional. A clean setup needs no entries. If you
saved overrides in an older version, the launcher shows them here for
review. Display overrides in this box still take priority.

## Credits

- **[VIctory](https://github.com/Marvisak/VIctory)** by Marvisak and its
  contributors is the base of everything here. Licensed GPL-3.0-or-later; so
  is this fork.
- **[XCL](https://github.com/ivall/xcl)** by ivall and its contributors
  (GPL-2.0-only) was used as a reference for how the same title behaves under
  another layer. Fixes inspired by it were written anew in VIctory's code.
- [SousaTrashBin's larp RC6](https://github.com/SousaTrashBin/larp/releases/tag/v1.3.0-experimental-rc.6)
  informed the descriptor tracking, texture copies and buffer allocation
  changes here, including Jaxe's work on command recording and dispatches.

## LARPSLOP

LARPSLOP is a launcher for larp (`launcher\`). Its zip on the Releases page
holds larpslop.exe, larp.exe, the DirectX 12 runtime larp brings, AMD's
FidelityFX runtime for FSR (`fsr\`, with AMD's license), Intel's XeSS
runtime (`xess\`, with Intel's license), SDL3 for PlayStation pads
(`SDL3.dll`, with its license) and the replacement shaders.
Unzip it anywhere, start larpslop.exe and choose the folder of your own copy
of the game.

### First launch

Press **Play** to start. The first run translates shaders and compiles
graphics pipelines for your card and driver. The launcher shows the count
and elapsed time. Keep the cache so later starts can reuse that work.

The launcher checks for a DirectX 12 card with Shader Model 6.6, mesh
shaders and wave operations, a CPU with AVX2, 64-bit Windows 10 1909 or
newer, and at least 12 GB of RAM. See **Settings → Advanced → System
information** for your PC's details.

### Picture and performance

- Under **Display → Advanced graphics → Console**, Series S uses less
  memory and lower detail. It requires a working upscaler. Choose FSR,
  DLSS or XeSS under **Upscaler** in the same section.
- Settings, Display, Frame-rate cap picks the most frames a second the game
  draws (from 0.2.6): 30, the default and what LARPSLOP is tested at, or 40 or
  60, the game's own steps. `LARP_FRAME_RATE` in the Extra switches (a whole
  number from 1 to 60) overrides it, and the setting says so.
- Settings → Display → Advanced graphics → Ray-traced moving shadows (from 0.3.2) turns the game's
  own ray-traced shadows of things that move on or off, the same setting as
  F10's (`rt_dynamic_shadows` in the game's `settings.ini`). It starts off:
  on the tested PC it caused the long hitches (the longest frame went from
  1.3 s to 0.29 s). The launcher turns it off once, for a player who hasn't
  set it; your own choice, then or later, stays.
- **Display** has four more switches. Expand **Advanced graphics** for
  anti-aliasing and stretching.
  - Game's own anti-aliasing. While FSR or DLSS upscales the picture, the
    game's own anti-aliasing (TAA) is now off, since the upscaler smooths the
    edges itself (from upstream larp). On, the game's own runs as well, as it
    did before (`LARP_KEEP_GAME_TAA=1`).
  - First-person view: the view from the character's eyes, the same setting
    as F10's (`first_person` in the game's `settings.ini`). F7 switches it in
    the game. It works on the version of the game larp knows.
  - Skip the intro: the game starts at its menu, without its intro movie
    (`LARP_SKIP_INTRO=1`).
  - Stretch to fill. In a window or on a screen that is not 16:9 the picture
    now keeps its shape, with black bars beside it or above and below (from
    upstream larp). On, it is stretched to fill, as it was before
    (`LARP_STRETCH=1`).
- Settings → Advanced → Caches → Compile threads (from 0.3.5) picks how many processor
  threads compile the pipelines:
  - Automatic, the default: three quarters of them, as in every LARPSLOP up
    to 0.3.3.
  - Maximum: all of them, 24 at most (`LARP_PIPELINE_WORKERS` set to that).
  - Less memory: no more than the PC's memory fits, 4 with 16 GB, 6 with
    24 GB, 12 with 32 GB (`LARP_PIPELINE_MEMORY_CAP=1`). 0.3.4 did this for
    everyone, which made the first start take two to three times as long on
    a PC with 16 or 24 GB. Pick it if the PC runs out of memory or the game
    closes while compiling.
  A `LARP_PIPELINE_WORKERS` line in the Extra switches overrides all three,
  and the setting says so.
- Settings, Display, Borderless full screen (from 0.4, on from the start):
  the game covers the whole screen without a frame as it starts
  (`LARP_BORDERLESS=1`). Off, it opens in a window. Alt+Enter still switches
  between the two.
- **Settings → Advanced → Caches → Keep playing while compiling** is on by default
  again in 0.6.1. The launcher keeps your saved choice. During play, it can
  skip a draw for up to 1.5 seconds while its graphics pipeline compiles
  (`LARP_PIPELINE_SKIP_MS=1500`). The game still waits for compute pipelines
  and when more than 32 pipelines are being made at once.
- From 0.5 larp spends less time on the PC's side of each frame: memory comes
  from mimalloc, textures are made on the worker that unpacks them, the
  copies' fence is signalled sooner, lists sent ahead of a submission go in
  one call, and many smaller trims and lock, fence and cache fixes (several
  from [SousaTrashBin](https://github.com/SousaTrashBin/larp)'s larp fork).
  Some texture layouts the game asks for (swizzled and 1D ones) now get the
  right size, and a read state it shares between queues is passed on as
  such. The translations are unchanged, so nothing compiles again apart
  from six ray-tracing pipelines (their shaders no longer count in a
  release), which take seconds.
- Settings → Controls → Advanced controls → Throttle ease (from 0.5, off from the start): with
  the keyboard at a vehicle's controls, the throttle key takes 200 to 800 ms
  to reach full and as long to fall back, so tapping it holds the throttle
  part-way (to keep the revs in a gauge, say). Also in F10, Controls, and
  `LARP_THROTTLE_EASE`. On foot the key still shoots at once.
- Intel XeSS as a third upscaler (from 0.5.1): Settings → Display → Advanced graphics → Upscaler,
  XeSS, or F10, Upscaler, or `LARP_UPSCALER=xess`. It runs on any card, and
  only when picked: Automatic is still DLSS where the card has it, else FSR.
  The zip brings Intel's signed `libxess.dll` (XeSS SDK 3.0.2) in `xess\`,
  with Intel's license (`xess\LICENSE.txt`); `LARP_XESS_PATH` names another
  folder. Its preset follows the upscaler mode (quality draws at two thirds,
  XeSS's ultra quality). Sharpening and frame generation apply to it as to
  DLSS. It is new: if the picture crawls or shimmers under XeSS,
  `LARP_XESS_JITTER=negate` in the Extra switches flips the jitter it is
  given, and a report helps.
- **Settings → Display → Advanced graphics → FSR version** offers Automatic, FSR 4 and FSR 3.1.
  Automatic lets the runtime choose. FSR 4 requests a 4.x upscaler, and
  FSR 3.1 requests a 3.1.x upscaler. Availability depends on the card and
  driver. If the requested family is unavailable, the runtime chooses a
  version it supports. An explicit `LARP_FSR_VERSION` in Extra switches
  takes priority. The session log reports which version actually ran.
- **Settings → Advanced → Speed-ups** (from 0.7.0, on by default) sends
  six optimizations measured on an RX 7900 XTX: AMD shader translations for
  one screen-probe program, one tiled lighting program, one pixel program
  and three lighting gathers (`LARP_PROBE_GRID`, `LARP_TILE_LOOPS`,
  `LARP_PIXEL_ROUND`, `LARP_LEGACY_NONZERO`, `LARP_SCALAR_HOT`), and a higher
  game priority while its window is in front (`LARP_PLAY_PRIORITY`). The
  translations change only their own programs and give the same picture.
  On the tested card (4K output, FSR 4 Quality) the frame rate rose from
  about 39–40 to 42–44 fps in the test scenes. Compatibility mode and Safe
  launch leave them out; an Extra switch for one of them wins.
- XeSS frame generation (from 0.7.0, experimental): Settings, Display,
  Frame generation on and Advanced graphics → Frame generator → XeSS, or `LARP_FRAME_GENERATOR=xess`.
  Intel's own swap chain makes the pictures and XeLL lowers latency: 2× on
  AMD and NVIDIA cards, up to 4× on Intel Arc. It works beside any upscaler,
  FSR 4 included. It is made when the game starts, so an F10 choice applies
  at the next start. The zip adds Intel's signed `libxess_fg.dll` and
  `libxell.dll` (XeSS SDK 3.0.2) and `third-party-programs.txt` in `xess\`.
  It has not been tested on hardware yet: if the screen stays black or the
  game closes, set the frame generator back to Automatic.
### Settings and shortcuts

- **Game → Saves** lets you back up, import and restore saves. Keep a
  backup before replacing a slot.
- **Controls** lets you search for an action and assign up to three keys.
- **Advanced → Caches** lets you move the cache or limit the stream cache.
- **Advanced** also holds Compatibility mode, automatic tuning and Extra
  switches. The launcher flags lines it cannot use.
- Press **Ctrl+,** for Settings, **Ctrl+F** inside Settings to search,
  **Ctrl+L** for the log and **Ctrl+I** for system information.

### Controllers and keyboard

- PlayStation pads (DualSense, DualShock 4) work over USB and Bluetooth
  through the bundled `SDL3.dll` (from 0.2.5). Xbox pads work with or
  without it. SDL starts in the background (from 0.3.0): when it takes
  longer than 2 seconds, the pads are read through XInput until it is ready,
  an idea from [Vaahtopahvi](https://github.com/Vaahtopahvi)'s pull
  request #9.
- Keyboard and mouse (from 0.2.9): a PC layout (WASD, the mouse turns the
  camera, the wheel swaps weapons; from 0.3.3 the vehicle keys take over by
  themselves at the wheel of a car, bike or boat or the controls of an
  aircraft, and the on-foot keys elsewhere, from upstream larp's seat reader,
  Darner's; Caps Lock still switches them by hand; from 0.3.6 I, J, K and L
  push the right stick up, left, down and right, for the prompts that want
  it pushed one way or turned, which the mouse cannot do: in the world it
  turns the camera, not the stick; from 0.3.7, at the controls of a plane or
  helicopter, W and S push the nose down and pull it up, A and D roll, Shift
  is the throttle and Ctrl the brake, where W and S were throttle and brake
  as in a car and the game's prompt to pull the stick back showed S), or
  `pad`, larp's older
  keys that stand in for pad buttons. Settings, Controls in the launcher and F10, Controls and
  Keys in the game change the same settings (the layout, mouse look, its
  speed and inversion, how fast the keys steer, and each action's key), kept
  in the game's `settings.ini`. While the game runs the launcher only shows
  them.
- Button prompts (from 0.3.0): the buttons the game shows follow your
  controls. Settings, Controls, Button prompts (and F10, Controls in the
  game): Automatic shows PlayStation symbols when a PlayStation pad is
  connected as the game starts, the keys you press when no pad is (a key cap
  of each key bound in Controls, LMB and RMB for the mouse buttons; from
  0.3.6 the right stick shows its keys too, where it kept its pad picture
  before; a control with no key keeps its pad picture), and the game's own
  Xbox pictures
  otherwise. Xbox, PlayStation and Keyboard pick one. It is picked as the
  game starts, so a pad connected or a key changed later shows at the next
  start. `LARP_PROMPTS` (auto, xbox, playstation, keys) in the Extra switches
  overrides it. Ported from upstream larp's prompts, both styles.
- Raw mouse look (from 0.3.1): in the world the mouse turns the camera by
  exactly as far as it moves, as raw input does in a PC game: no stick dead
  zone, curve, top speed or speed-up, and the camera stops when the mouse
  stops. Look sensitivity scales it, and aiming slows it as it slows the
  stick. Menus and the weapon wheel take the mouse as the right stick still.
  Settings → Controls → Advanced controls → Raw mouse look (and F10, Controls) turns it off: the
  mouse is the right stick everywhere, as before. `LARP_RAW_MOUSE` (on, off)
  in the Extra switches overrides it. It works on the version of the game
  larp knows; on another the mouse stays the right stick. The camera hook is
  upstream larp's direct mouse camera, [IndianStalker](https://github.com/IndianStalker)'s
  port of Darner's.
- Vehicle camera (from 0.3.3): in a vehicle the game turns the camera back
  behind it. With raw mouse look it now waits until the mouse has been still
  for 1.5 seconds, so driving on doesn't pull the camera away from where you
  turned it. Settings → Controls → Advanced controls → Vehicle camera (and F10, Controls): After
  the mouse (the default), Stays (never turned back) or Game (the game's
  own). `LARP_VEHICLE_AUTO_CENTER` (auto, off, on) in the Extra switches
  overrides it. After upstream larp's auto-centre bypass, Darner's.
### Logs and updates

- Each session's log is kept, with its frame rate, how much of the time it was
  at its cap and, when the game ends with an error, the cause larp's output
  names. A log can be exported as a zip, with your Windows user name, PC name
  and folders taken out if you like. Review the ZIP before sharing it.
- It keeps itself up to date (from 0.2.0 on): at each start, and every six
  hours while it is open, it asks GitHub's API for this repository's releases,
  downloads a newer LARPSLOP zip in the background and puts it in its folder at
  the next start, or at once with Restart and update. Only a zip whose
  signature matches the key built into the launcher goes in; the files the
  player added to the folder stay. Settings, About turns it off. A launcher
  built from the source (no larp.exe beside it) is never replaced; a folder
  you staged yourself is, by a newer release, unless you turn it off.
- Its saves, logs and settings live in `%LOCALAPPDATA%\larpslop`; the caches
  stay in larp's own folder unless you choose another.
- It needs the WebView2 runtime, which Windows 11 has. Build it with
  `launcher\build-launcher.ps1` (the .NET Framework's own C# compiler, nothing
  downloaded) and `scripts\stage-larpslop.ps1`.

## AMD

This fork runs on AMD Radeon cards (tested on an RX 7900 XTX, RDNA3), which
run waves of 32 and 64 lanes:

- Shaders are translated for 64-lane waves. A program the 64-lane form
  refuses is translated again in the 32-lane form, and the 16-bit wave sums
  work on partial 64-lane waves. `LARP_HOST_MAX_WAVE=32` translates every
  program in the 32-lane form.
- On an AMD card with waves of 32 and 64, the console's float max and min,
  legacy products, medians and fractions are translated as the card's own
  instructions (`LARP_RDNA_FLOAT`, bits 1, 2, 4 and 8; `0` spells them all
  out as before).
- The view heaps hold 1,000,000 views on every card: the replacement shaders
  are built for that heap (AMD offers more, which moved their slots).
- RX 6000 cards (RDNA2, told apart by their device id from LARPSLOP 0.3.7;
  a card the table does not know, and every AMD card before 0.3.7, by a
  driver without buffer views by byte offset, which took an RX 7000 or
  RX 9000 card on an old driver for one) lose the device seconds into the
  world: their driver makes wrong
  addresses from some descriptor heap indices. There, a heap index is read as
  one value for the wave before its handle is made (`LARP_HEAP_FIRST_LANE=1`,
  on there and off elsewhere), as found by the testers of
  [larp-amd](https://github.com/iceboerg00/larp-amd) (their 4.2 has it too).
  One compute program still faulted with it on an RX 6650 XT and ran with its
  heap indices marked non-uniform instead, so on an RX 6000 card that program
  (`3e28ebd6128bd351`) is marked so, as is one that hung an RX 6800 XT
  minutes into the world (`3e7c51f5a390d0f0`). `LARP_HEAP_NONUNIFORM` sets
  the list: `0`, program hashes, or as a test `compute` or `all` (AMD's
  compiler crashes on one compute program marked so on an RX 7900 XTX). Other
  cards translate as before.
- RX 9000 cards (RDNA4, device ids 0x75xx): AMD's compiler crashes making a
  pipeline before the menu when a buffer's size is read through the handle its
  loads use. There a buffer is measured through a handle of its own
  (`LARP_SIZE_HANDLE=1`, on there and off elsewhere), from upstream larp.
- FSR and DLSS are found without a switch: AMD's FidelityFX runtime
  (`amd_fidelityfx_loader_dx12.dll`, FSR upscaling and frame generation) in
  `fsr\` beside larp.exe, beside larp.exe itself or in the game's folder, and
  NVIDIA's DLSS model (`nvngx_dlss.dll`) in `dlss\` beside larp.exe or in the
  game's folder. `LARP_FSR_PATH` and `LARP_DLSS_PATH` still name a folder.
  LARPSLOP's zip brings AMD's signed FidelityFX DLLs in `fsr\`, with AMD's
  license (`fsr\license.md`).
- FSR and DLSS draw at the quality size unless told otherwise (from LARPSLOP
  0.2.7): two thirds of each side of the output, the size the game's own
  upscaler draws at on the console (2560 × 1440 for a 3840 × 2160 output). It
  was performance, half of each side, which looked blurry. In the game, F10,
  Upscaler mode and Upscaler sharpening change it; `LARP_UPSCALER_SCALE`
  (quality, balanced, performance, ultra performance, or a part from 0.33 to
  1) overrides it.
- Frame generation (off unless turned on: F10, Frame generation) keeps the
  game's interface out of the generated pictures and spaces the pictures it
  shows evenly (from upstream larp). `LARP_FG_HUDLESS=0` and
  `LARP_FG_PACE_MADE=0` turn each back to how it was.
- Phone calls play their voices (from upstream larp), and the speakers in the
  world, the far side of a phone call and TVs among them, are heard: the
  console DSP's mono convolutions (the phone-speaker effect) are computed on
  the CPU instead of left silent (upstream larp). `LARP_DSP_GAIN` (0 to 4)
  scales them if they clip, and `LARP_DSP_CONVOLVE=0` leaves them silent.
- The title's idle and lowest threads run at below normal, so they are not
  starved behind the layer's own threads (`LARP_TITLE_PRIORITIES=0` leaves the
  title's priorities as asked; `LARP_TITLE_PRIORITY_CAP=1` also makes its
  above-normal and highest threads normal).
- Where Windows' bottom-up address randomization is off for larp (Exploit
  protection), larp's own memory and the driver's would fill the low 4 GB,
  where the game needs a 185 MB block in its graphics setup (it stopped there,
  `0x80000003`, once the caches were full). larp then keeps the free part of
  that space for the game from the start (`LARP_LOW_MEMORY`: `keep` or
  `leave` decides it yourself).
- From upstream larp (LARPSLOP 0.2.9): the audio stall that stopped the game
  about 15 seconds in when no playback device opens; a hang where a job
  waited forever on an object it couldn't find; placed views that grew for
  the whole run (`LARP_OWNERLESS_VIEWS` keeps 1,048,576 of them) and three
  more leaks; BC7 textures from the compressed streams decoded one pixel off
  (`LARP_BCPACK_OLD_BC7=1` reads them as before); a newer save that doesn't
  read no longer hides the last good one; one-time drawing (character
  decorations, lighting tables) waits for its pipeline instead of being
  dropped; the driver's pipeline blobs are kept per card and driver.
- From upstream larp 1.1.11 (LARPSLOP 0.3.4):
  - Pipelines: compute programs are made first. Upstream's count of workers
    by the processors and the installed memory, more while the game is held
    at its menu, was the default in 0.3.4 only; from 0.3.5 it is
    `LARP_PIPELINE_MEMORY_CAP=1` (the launcher's Less memory), and the
    workers are three quarters of the processor threads again.
    The graphics pipelines the game drew are remembered and, memory
    allowing, kept loaded from the next start
    (`LARP_KEEP_DRAWN_PIPELINES=0` doesn't).
    `LARP_PIPELINE_CACHE_DIR`, or `pipeline_cache_dir` in the game's
    `settings.ini`, puts the pipelines in a folder of their own.
  - Less processor time and memory in the layer's own work: the views it
    makes, the copies of the game's memory, and the release of what the game
    has ended, which a background thread now does.
  - A size below 3840 × 2160 is the swap chain's own size, and a Series S
    outputs 1920 × 1080.
  - Borderless windows: no "No signal" on 240 Hz monitors, and the taskbar
    stays behind the game.
  - Laptops with two cards use the fast one.
  - Audio: mixing no longer waits for a sound being decoded.
  - When the card is lost, the log says more: Windows' own time-out settings
    and what the card was doing. The log names a pipeline the game waited
    250 ms or more for.
  - `LARP_SKIP_BINK` (`1`, `all`) skips the game's movies, `LARP_AGILITY=0`
    runs on Windows' own DirectX 12, and `LARP_TITLE_WATCHDOG=0` stops the
    game from ending itself after a 30 second stall.
- From [larp-amd](https://github.com/iceboerg00/larp-amd) and the pull
  requests open there (LARPSLOP 0.3.7):
  - The game's own range allocator runs under its lock: two of its threads
    could break its lists, and the game hung at a busy place until its
    watchdog ended it (found in VIctory, pull request 466).
  - Memory on the card is no longer let go after 2 seconds when the card is
    full (upstream larp's, in LARPSLOP since 0.3.4): larp-amd saw an RX 6800 XT
    fault in freed memory right after a save loaded.
  - A copy of a texture into a readback block puts the texture in a
    copy-source layout first: the in-game phone's photos came out black on
    RX 7000 and RX 9000 cards there (pull request 393).
  - After a change of render size or upscaler mode, views the game has ended
    no longer keep the old size's memory on the card (pull request 444).
  - When the card is lost with `LARP_D3D12_DRED=1`, a list that stopped at a
    barrier names the draws around it (pull request 489's second part).
- `LARP_PLAIN_SAVES=1` loads saves that are not encrypted.
- `LARP_PIPELINE_PROGRESS=1` also writes the count shown while pipelines are
  made to the log, once a second (LARPSLOP reads it).
- A pipeline whose making doesn't end (a driver's compile that never
  returns, as on a player's RX 6000) no longer holds the game at its menu or
  loading screen forever (from LARPSLOP 0.3.2): after 60 seconds the log
  names its shaders, and after `LARP_PIPELINE_LET_GO_S` seconds (120; `0`
  never) it is let go: nothing waits for it, and its draws are dropped until
  it is made. `LARP_RAY_TRACING=0` turns host ray tracing off for a run, to
  find a fault: the programs that trace rays are not made, and the lamps
  whose shadows are traced light nothing, so it is not for play.
- Input scripts (`LARP_INPUT_SCRIPT`) can time a step from the end of the
  menu's pipeline hold (`h<seconds>`).
- `larp translate` with `LARP_TRANSLATE_RUN_PATH=1` runs a whole archive
  through the run's translation and lists each program it drops.

When something goes wrong:

- A crash report (printed, and appended to `crashes.log` in the title's data
  folder) names the host pipelines being made at that moment, with their
  shaders: a driver that faults while it compiles points at them.
  `LARP_SKIP_PIPELINES=<hash>,...` leaves out the pipelines with those
  shaders (on an RX 7000 or RX 9000 card it defaults to `06a8af4c912176a2`,
  which AMD's driver hangs or crashes on in a zoom-in in story missions;
  `LARP_SKIP_PIPELINES=none` draws it);
  `LARP_PIPELINE_WORKERS=1` makes pipelines one at a time.
- The log starts with the build and every `LARP_*` variable the run was given
  (`config:` lines; `LARP_CONFIG_LINE=0` leaves them out). They show your
  folders: edit those out before you post a log if you like.
- Diagnostics builds (`--features diagnostics`): `LARP_AB=<seconds>,<switch>,...`
  turns switches on and off while the title runs, so one run measures both
  sides.
## Building

Requirements: Windows 10/11 x64, Rust (pinned in `rust-toolchain.toml`), a
C++17 compiler, and `dxc` (the one `DXC` names, else the newest of the Windows
Kits, else `dxc` on the path).

```powershell
cargo build --release -p larp
target\release\larp.exe run <game dir>\<the title's exe> --execute
```

## High-resolution rendering

Large compute passes can exceed the size of a single dispatch and leave
part of the image unfinished. When FSR, DLSS or XeSS reports an internal
render size above 4,000,000 pixels, the renderer automatically splits more
of these passes into smaller dispatches. The output resolution alone
doesn't determine whether this happens.

In the launcher's **Extra switches**, use `LARP_SPLIT_UNREAD=1` to force
this behavior at any size, including with the game's built-in renderer.
Extra dispatches can cost GPU time. Use `LARP_SPLIT_UNREAD=0` to restore
the previous limits or remove the switch to return to automatic selection.

## Diagnostics

The source tree includes frame timing, memory and image checks in
`docs/performance.md`. Detailed frame logging is off by default.

## License

GPL-3.0-or-later. See [LICENSE](LICENSE).
