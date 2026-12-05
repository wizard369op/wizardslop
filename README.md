# larp

A modified version of [VIctory](https://github.com/Marvisak/VIctory), a
compatibility layer that runs an Xbox Series title natively on Windows from
files the user supplies.

**This repository contains no game files, code or assets.** You need your own
copy of the game. It is not affiliated with or endorsed by the game's
developer or publisher.

## Credits

- **[VIctory](https://github.com/Marvisak/VIctory)** by Marvisak and its
  contributors is the base of everything here. Licensed GPL-3.0-or-later; so
  is this fork.
- **[XCL](https://github.com/ivall/xcl)** by ivall and its contributors
  (GPL-2.0-only) was used as a reference for how the same title behaves under
  another layer. Fixes inspired by it were written anew in VIctory's code.

## AMD

This fork runs on AMD Radeon cards (tested on an RX 7900 XTX, RDNA3), which
run waves of 32 and 64 lanes:

- Shaders are translated for 64-lane waves. A program the 64-lane form
  refuses is translated again in the 32-lane form, and the 16-bit wave sums
  work on partial 64-lane waves. `LARP_HOST_MAX_WAVE=32` translates every
  program in the 32-lane form.
- The view heaps hold 1,000,000 views on every card: the replacement shaders
  are built for that heap (AMD offers more, which moved their slots).
- The title's idle and lowest threads run at below normal, so they are not
  starved behind the layer's own threads (`LARP_TITLE_PRIORITIES=0` leaves the
  title's priorities as asked; `LARP_TITLE_PRIORITY_CAP=1` also makes its
  above-normal and highest threads normal).
- `LARP_PLAIN_SAVES=1` loads saves that are not encrypted.
- Input scripts (`LARP_INPUT_SCRIPT`) can time a step from the end of the
  menu's pipeline hold (`h<seconds>`).
- `larp translate` with `LARP_TRANSLATE_RUN_PATH=1` runs a whole archive
  through the run's translation and lists each program it drops.

When something goes wrong:

- A crash report (printed, and appended to `crashes.log` in the title's data
  folder) names the host pipelines being made at that moment, with their
  shaders: a driver that faults while it compiles points at them.
  `LARP_SKIP_PIPELINES=<hash>,...` leaves out the pipelines with those
  shaders; `LARP_PIPELINE_WORKERS=1` makes pipelines one at a time.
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

## License

GPL-3.0-or-later. See [LICENSE](LICENSE).
