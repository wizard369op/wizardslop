// LARPSLOP launcher: a stand-in for larpslop.exe, so the window's page can be opened in a browser and shot
// headless. Only in the source; build-launcher.ps1 leaves it out. Pick a state with the hash, ",still" stops the motion:
//   home     first-start first-wrong first-found first-offered checking rechecking cant-run cant-fixable cant-vcrt (its
//            one fix on the slab) cant-sm66 (only the shader model missing: update the driver) cant-sm66-other (the same on
//            a card not of the DirectX 12 Ultimate families) cant-three (three things stop the game) should should-warn ready
//            ready-notes (the line under Play: four notes) norelease nofiles larptree clearing moving (the caches being
//            moved: Cancel) host-error (a command that failed in the host)
//   play     starting starting-first compiling-early compiling (the first start, the game held at its menu)
//            second-batch (the title has its input; the batch after Start) running ended failed failed-backup (Play
//            refused: the automatic backup failed) failed-backup-details (its "What happened and what to try")
//            failed-backup-settings (its Game settings pressed)
//            crash (= crash-gpu-removed) crash-details (its "What happened and what to try")
//            crash-<cause> for each cause: cpu vcrt os gpu-removed commit version files
//            driver title self panic abort oldgpu nodevice nomesh error; crash-code (no cause, an exit code only)
//   system   pc-should pc-tested pc-cant pc-fixable pc-checking pc-unknown pc-extras (Smart App Control, two cards)
//            pc-more (Windows 10, little free space, a small page file, no Media Feature Pack) pc-win10 (can't: too
//            little memory) pc-fixable-two (two fixes) pc-rechecking (Check again on the pc-should PC) pc-files (larp's
//            files missing) pc-rdna2 pc-rdna4 pc-laptop (little card memory and memory: Use Series S) pc-laptop-s (the
//            same, the game set to run as a Series S) pc-laptop-nos (the same, no FSR beside larp.exe: no Use Series S)
//            pc-1909 (Windows 10 1909: whether the card has mesh shaders isn't known) pc-over-settings (opened from
//            Settings, Advanced) pc-over-settings-closed (then closed: Settings comes back)
//   settings settings (= settings-game) settings-earlier (the earlier launcher's saves) settings-display
//            settings-display-s (the Series S picked) settings-display-nos (no FSR beside larp.exe: the Series S can't be picked)
//            settings-display-extra (a frame-rate cap the Extra switches set) settings-display-more (the page's lower
//            rows: first person and skip the intro on) settings-controls (PC keys and mouse)
//            settings-controls-pad (pad keys) settings-controls-capture (a key being changed) settings-controls-refused (F10
//            pressed for it) settings-controls-conflict (a key bound twice, keys and the mouse changed) settings-controls-nomouse
//            (mouse look off) settings-controls-running (the game running: read-only) settings-controls-error (a change not saved)
//            settings-caches settings-caches-max (the most compile threads picked) settings-caches-memory (those the memory
//            fits) settings-caches-extra (a count the Extra switches set) settings-caches-running settings-caches-zero (an
//            empty stream cache: 0 bytes) settings-caches-moving (the caches being moved) settings-game-moving (Game
//            while they move: Back up waits) move-confirm (Move's confirm) move-unfinished (its confirm, an earlier
//            move's copy left in the folder) move-stopped (a move stopped from its Cancel)
//            move-refused (Move to a folder that isn't empty) settings-caches-elsewhere (the pipeline cache in a folder
//            the Extra switches name) old-caches (Change folder: the old caches offered for deleting) old-caches-keep
//            (the same, a folder LARPSLOP leaves alone) old-caches-failed settings-game-backup-error (the last automatic
//            backup failed) saves-backup-moving (Back up while the caches move) settings-advanced
//            settings-advanced-xt (RX 7900 XT) settings-advanced-note (lines not passed on, a switch that changes the shader cache) settings-about
//            settings-display-running settings-advanced-running (the game running: the line that says why options are dimmed)
//            settings-advanced-updating (the update going in: Play once dimmed, and why) settings-advanced-safe (Play
//            once's dialog, an RX 7900 XT with its optimizations and Speed-ups on)
//   log      log (the last session) log-crash log-cap60 (a session at the 60 fps cap) log-filtered (warnings, a search) log-following (the running game's)
//            log-compiling (the first start's count, live) log-empty log-copy-failed (Copy, the clipboard held elsewhere)
//            log-compare (Compare sessions)
//   dialogs  export export-wait (with its Cancel) export-stopped (that Cancel pressed) export-done export-failed
//            export-gone (the log gone from its folder) clear (= clear-shaders) clear-pipelines stop import-wait (the
//            look for saves, with its Cancel)
//   saves    saves-manage (the save manager: the player's saves and the backups) saves-read-wait (reading them, with
//            its Cancel) saves-read-stopped saves-backup-wait saves-backup-stopped saves-backup-done
//            saves-backup-failed saves-manage-empty (no saves, one backup) saves-manage-moving (the caches began to move
//            while the saves were read: no Back up, and why)
// ",focus=<key>" puts the keyboard on the control with that data-key (its ring shown, as after a key).
// ",text=115" or ",text=130" opens it at that Text size (Settings, Game), on <html> as the host puts it.
// Every number, name, time, path and log line below is made up, of the size a real PC shows, in larp.exe's own
// formats.
(function () {
  'use strict';
  var parts = (location.hash || '#ready').slice(1).split(',');
  var hash = parts[0] || 'ready';
  if (parts.indexOf('still') >= 0) document.documentElement.classList.add('still');
  var textSize = parts.indexOf('text=130') >= 0 ? '130' : parts.indexOf('text=115') >= 0 ? '115' : '100';
  if (textSize !== '100') document.documentElement.setAttribute('data-text-size', textSize);
  var now = Date.now();
  function ago(s) { return new Date(now - s * 1000).toISOString(); }
  function stamp(s) {
    var d = new Date(now - s * 1000), p = function (x) { return (x < 10 ? '0' : '') + x; };
    return 'larpslop-' + d.getFullYear() + p(d.getMonth() + 1) + p(d.getDate()) + '-' + p(d.getHours()) + p(d.getMinutes()) + p(d.getSeconds()) + '.log';
  }

  // ---- the PC check: rows as Compat.Judge makes them ----
  function row(id, status, reasons, extra) {
    var r = { id: id, status: status, reason: reasons[0] || null, reasons: reasons };
    for (var k in extra || {}) r[k] = extra[k];
    return r;
  }
  function gpu(status, reasons, name, vendor, device, extra) {
    var r = row('gpu', status, reasons, { oldWindows: false, name: name, vendorId: vendor, deviceId: device, driver: vendor === '0x10de' ? '32.0.15.6636' : '32.0.21025.1024',
                                          shaderModel: '6.8', featureLevel: '12_2',
                                          lanesMin: 32, lanesMax: vendor === '0x1002' ? 64 : 32, software: false, barriers: true, rtTier: 11 });
    for (var k in extra || {}) r[k] = extra[k];
    return r;
  }
  var T = {
    gpu: gpu('tested', [], 'AMD Radeon RX 7900 XTX', '0x1002', '0x744c'),
    cpu: row('cpu', 'tested', [], { name: 'AMD Ryzen 7 7800X3D 8-Core Processor', vendor: 'AuthenticAMD', threads: 16, cores: 8, missing: [] }),
    vram: row('vram', 'tested', [], { gb: 24 }),
    ram: row('ram', 'tested', [], { gb: 32 }),
    os: row('os', 'tested', [], { build: 26100, product: 'Windows 11 Pro', displayVersion: '24H2', win11: true, is64: true }),
    vcrt: row('vcrt', 'ok', [], { missing: [] }),
    disk: row('disk', 'ok', [], { freeGb: 812.4, cacheFreeGb: 812.4, kept: true }),
    files: row('files', 'ok', [], { missing: [] }),
    game: row('game', 'ok', [], { found: true, code: 'match', dlls: 'unknown' }),
  };
  function compat(over) {
    var rows = [], ids = ['gpu', 'cpu', 'vram', 'ram', 'os', 'vcrt', 'disk', 'files', 'commit', 'sac', 'game'];
    ids.forEach(function (id) { var r = over && id in over ? over[id] : T[id]; if (r) rows.push(r); });
    return { state: 'done', rows: rows };
  }
  var NV = gpu('ok', ['wave32'], 'NVIDIA GeForce RTX 4070', '0x10de', '0x2786');
  var INTEL = row('cpu', 'ok', ['intel-emulated'], { name: '13th Gen Intel(R) Core(TM) i5-13600K', vendor: 'GenuineIntel', threads: 20, cores: 14, missing: [] });
  var PCS = {
    tested: compat(),
    // an AMD card and processor of the same kind, not tried
    should: compat({
      gpu: gpu('ok', ['rdna-untested'], 'AMD Radeon RX 7800 XT', '0x1002', '0x747e'),
      vram: row('vram', 'warn', ['vram-mid'], { gb: 16 }),
      cpu: row('cpu', 'ok', [], { name: 'AMD Ryzen 5 7600X 6-Core Processor', vendor: 'AuthenticAMD', threads: 12, cores: 6, missing: [] }),
      disk: row('disk', 'ok', [], { freeGb: 412.3, cacheFreeGb: 412.3, kept: false }),
    }),
    // another maker's card and processor, Windows 10, a few things that fall short
    shouldMore: compat({
      gpu: NV,
      vram: row('vram', 'warn', ['vram-mid'], { gb: 12 }),
      cpu: row('cpu', 'ok', ['intel-emulated'], { name: '13th Gen Intel(R) Core(TM) i7-13700K', vendor: 'GenuineIntel', threads: 24, cores: 16, missing: [] }),
      os: row('os', 'ok', ['win10-untested'], { build: 19045, product: 'Windows 10 Pro', displayVersion: '22H2', win11: false, is64: true }),
      disk: row('disk', 'warn', ['disk-low'], { freeGb: 31.6, cacheFreeGb: 31.6, kept: false }),
    }),
    // the tested card and processor, too little memory
    shouldWarn: compat({ ram: row('ram', 'warn', ['ram-low'], { gb: 16 }) }),
    cant: compat({
      gpu: gpu('fail', ['no-sm66', 'no-tier3', 'no-mesh', 'no-waveops', 'no-barriers'], 'NVIDIA GeForce GTX 760', '0x10de', '0x1187',
               { shaderModel: '6.5', featureLevel: '11_0', barriers: false, rtTier: 0 }),
      vram: row('vram', 'warn', ['vram-low'], { gb: 2 }),
      cpu: row('cpu', 'fail', ['no-avx2', 'few-threads', 'intel-emulated'], { name: 'Intel(R) Pentium(R) Gold G5400 CPU @ 3.70GHz', vendor: 'GenuineIntel', threads: 4, cores: 2,
                                                         missing: ['AVX', 'AVX2', 'BMI1', 'BMI2', 'FMA'] }),
      ram: row('ram', 'warn', ['ram-low'], { gb: 16 }),
      os: row('os', 'ok', ['win10-untested'], { build: 19045, product: 'Windows 10 Home', displayVersion: '22H2', win11: false, is64: true }),
      disk: row('disk', 'ok', [], { freeGb: 212.0, cacheFreeGb: 212.0, kept: false }),
    }),
    fixable: compat({
      vcrt: row('vcrt', 'fail', ['vcrt-missing'], { missing: ['msvcp140.dll', 'vcruntime140_1.dll'] }),
      disk: row('disk', 'fail', ['disk-full'], { freeGb: 3.2, cacheFreeGb: 3.2, kept: false }),
    }),
    // another maker's card and processor, 12 GB of card memory, Windows 11 24H2
    shouldMock: compat({
      gpu: NV, cpu: INTEL,
      vram: row('vram', 'warn', ['vram-mid'], { gb: 12 }),
      disk: row('disk', 'ok', [], { freeGb: 412.3, cacheFreeGb: 412.3, kept: false }),
    }),
    // a laptop: 8 GB of card memory, 16 GB of memory
    laptop: compat({
      gpu: gpu('ok', ['wave32'], 'NVIDIA GeForce RTX 4060 Laptop GPU', '0x10de', '0x28a0'),
      cpu: row('cpu', 'ok', ['intel-emulated'], { name: '13th Gen Intel(R) Core(TM) i7-13700H', vendor: 'GenuineIntel', threads: 20, cores: 14, missing: [] }),
      vram: row('vram', 'warn', ['vram-low'], { gb: 8 }),
      ram: row('ram', 'warn', ['ram-low'], { gb: 16 }),
      disk: row('disk', 'ok', [], { freeGb: 212.6, cacheFreeGb: 212.6, kept: false }),
    }),
    // the same PC with two cards and Smart App Control on
    extras: compat({
      gpu: gpu('ok', ['wave32', 'two-cards'], 'NVIDIA GeForce RTX 4070', '0x10de', '0x2786', { others: ['Intel(R) UHD Graphics 770'] }),
      cpu: INTEL,
      vram: row('vram', 'warn', ['vram-mid'], { gb: 12 }),
      disk: row('disk', 'ok', [], { freeGb: 412.3, cacheFreeGb: 412.3, kept: false }),
      sac: row('sac', 'warn', ['sac-on'], { state: 1 }),
    }),
    // the same PC, the Visual C++ runtime missing: fixable here
    fixableVc: compat({
      gpu: NV, cpu: INTEL,
      vram: row('vram', 'warn', ['vram-mid'], { gb: 12 }),
      disk: row('disk', 'ok', [], { freeGb: 412.3, cacheFreeGb: 412.3, kept: false }),
      vcrt: row('vcrt', 'fail', ['vcrt-missing'], { missing: ['msvcp140.dll', 'vcruntime140_1.dll'] }),
    }),
    // an AMD card and processor not tried, 8 GB of memory, Windows 10: can't run
    win10: compat({
      gpu: gpu('warn', ['rdna2-hang', 'rdna-untested'], 'AMD Radeon RX 6600', '0x1002', '0x73ff'),
      vram: row('vram', 'warn', ['vram-low'], { gb: 8 }),
      cpu: row('cpu', 'ok', [], { name: 'AMD Ryzen 5 5600 6-Core Processor', vendor: 'AuthenticAMD', threads: 12, cores: 6, missing: [] }),
      ram: row('ram', 'fail', ['ram-tiny'], { gb: 8 }),
      os: row('os', 'ok', ['win10-untested'], { build: 19045, product: 'Windows 10 Home', displayVersion: '22H2', win11: false, is64: true }),
      disk: row('disk', 'ok', [], { freeGb: 98.5, cacheFreeGb: 98.5, kept: false }),
    }),
    // the known problems of two AMD generations
    rdna2: compat({
      gpu: gpu('warn', ['rdna2-hang', 'rdna-untested'], 'AMD Radeon RX 6800 XT', '0x1002', '0x73bf'),
      vram: row('vram', 'warn', ['vram-mid'], { gb: 16 }),
      disk: row('disk', 'ok', [], { freeGb: 412.3, cacheFreeGb: 412.3, kept: false }),
    }),
    rdna4: compat({
      gpu: gpu('warn', ['rdna4-crash', 'rdna-untested'], 'AMD Radeon RX 9070 XT', '0x1002', '0x7550'),
      vram: row('vram', 'warn', ['vram-mid'], { gb: 16 }),
      disk: row('disk', 'ok', [], { freeGb: 412.3, cacheFreeGb: 412.3, kept: false }),
    }),
    // larp's files not beside it; larp.exe itself not beside the launcher
    files: compat({ files: row('files', 'fail', ['files-missing'], { missing: ['D3D12\\D3D12Core.dll', 'shader-replace'] }) }),
    nolarp: compat({ files: row('files', 'fail', ['larp-missing'], { missing: [] }) }),
    // the card and processor could not be read
    unknown: compat({
      gpu: row('gpu', 'unknown', [], { oldWindows: false }), vram: row('vram', 'unknown', []), cpu: row('cpu', 'unknown', [], { missing: [] }),
    }),
    checking: { state: 'checking', rows: [] },
  };

  // ---- the sessions: figures as SessionStats makes them (larp's release build gives no memory figures) ----
  function figures(play, fps, atCap, median, p99, longest, dropped, pct, cap) {
    return { playSeconds: play, fpsAvg: fps, cap: cap || 30, atCapPct: atCap, median: median, p99: p99, longest: longest, droppedMax: dropped, droppedPct: pct,
             frames: Math.round(play * fps), cardMbPeak: null, sharedMbPeak: null, card: 'AMD Radeon RX 7900 XTX' };
  }
  var stats = figures(2650, 29.4, 71.2, 33.4, 48.9, 118.2, 372, 4.1);
  // (one session at the 60 fps cap)
  var stats2 = figures(3870, 43.8, 6.4, 22.6, 38.1, 160.4, 410, 5.2, 60);
  var stats3 = figures(720, 27.9, 61.0, 33.8, 55.0, 201.7, 512, 6.3);
  stats3.cardMbPeak = 8836; stats3.sharedMbPeak = 5300; stats3.cardBudgetMb = 7096;   // (an 8 GB card over its budget)

  // a cause's line as larp.exe writes it; reason and module as SessionStats takes them from it
  var GPU_WHAT = 'a command allocator did not reset (The GPU device instance has been suspended. Use GetDeviceRemovedReason to determine the appropriate action. (0x887A0005)); ' +
                 'device removed: The GPU will not respond to more commands, most likely because of an invalid command passed by the calling application. (0x887A0006); ' +
                 'no debug layer messages (LARP_D3D12_DEBUG=1, where the D3D12 has the layer; vkd3d-proton has none, and reports a fault in its own log with VKD3D_CONFIG=fault and VKD3D_DEBUG=err)';
  var CAUSES = {
    'cpu': { code: '0xC000001D', seconds: 2, cause: { id: 'cpu', line: null, reason: null, module: null } },
    'vcrt': { code: '0xC0000135', seconds: 1, cause: { id: 'vcrt', line: null, reason: null, module: null } },
    'os': { code: '0xC0000139', seconds: 1, cause: { id: 'os', line: null, reason: null, module: null } },
    'gpu-removed': { code: '0x887A0005', seconds: 754, cause: { id: 'gpu-removed', line: 'larp: host GPU failure: ' + GPU_WHAT, reason: '0x887A0006', module: null,
      where: 'phase 12: the world > layer: upscaler (FSR) (graphics queue, command 41 of 90: DrawIndexedInstanced, last done Barrier)' } },
    'commit': { code: '0xC0000005', seconds: 1310,
                cause: { id: 'commit', line: 'larp: Windows commit limit reached while committing 65536 bytes of physical pages: The paging file is too small for this operation to complete. (os error 1455).',
                         reason: null, module: null } },
    'version': { code: '1', seconds: 3, cause: { id: 'version', line: 'Error: no table of the pieces\' functions for this build (pieces): streamed buffers cannot be bound', reason: null, module: null } },
    'files': { code: '1', seconds: 1,
               cause: { id: 'files', line: 'Error: no replacement shaders: none of these folders exists: <folder>\\LARPSLOP\\shader-replace, <folder>\\shader-replace (LARP_SHADER_REPLACE=<folder> names another)',
                        reason: null, module: null } },
    'driver': { code: '0xC0000005', seconds: 1932,
                cause: { id: 'driver', line: 'larp: unhandled exception 0xc0000005 at amdxc64.dll+0x1a2b3c (read 0x10: nothing mapped there)', reason: '0xc0000005', module: 'amdxc64.dll' } },
    'title': { code: '0xC0000005', seconds: 2210,
               cause: { id: 'title', line: 'larp: unhandled exception 0xc0000005 at larp-image-0123456789abcdef.dll+0x23cf683 (write 0x0: nothing mapped there)', reason: '0xc0000005',
                        module: 'larp-image-0123456789abcdef.dll' } },
    'self': { code: '0xC0000094', seconds: 402, cause: { id: 'self', line: 'larp: unhandled exception 0xc0000094 at larp.exe+0x1234 (code f7 f9)', reason: '0xc0000094', module: 'larp.exe' } },
    'panic': { code: '101', seconds: 87, cause: { id: 'panic', line: 'thread \'larp-pipelines-progress\' panicked at crates\\larp-gpu\\src\\pipeline\\make.rs:10:5:', reason: null, module: null } },
    'abort': { code: '3', seconds: 611,
               cause: { id: 'abort', line: 'host abort (the process exits with code 3) on thread ThreadId(12) (larp-title-3): larp.exe+0x1234 < larp.exe+0x5678', reason: null, module: null } },
    'oldgpu': { code: '0xC0000005', seconds: 2,
                cause: { id: 'oldgpu', line: 'host device: no D3D12 device; command lists will not run error=the host device has no D3D12 enhanced barriers (D3D12_OPTIONS12.EnhancedBarriersSupported), which the layer requires',
                         reason: null, module: null } },
    'nodevice': { code: '0xC0000005', seconds: 2, cause: { id: 'nodevice', line: 'host device: no D3D12 device; command lists will not run error=No such interface supported (0x80004002)', reason: null, module: null } },
    'nomesh': { code: '0xC0000005', seconds: 3, cause: { id: 'nomesh', line: 'host device: mesh shaders supported=false', reason: null, module: null } },
    'error': { code: '1', seconds: 2, cause: { id: 'error', line: 'Error: creating <folder>: Access is denied.', reason: null, module: null } },
  };

  var sessions = [
    { id: stamp(26 * 3600), kind: 'game', start: ago(26 * 3600), bytes: 3.1e6, how: 'closed', seconds: 2710, code: '0', stats: stats, cause: null },
    { id: stamp(50 * 3600), kind: 'game', start: ago(50 * 3600), bytes: 1.2e6, how: 'crashed', seconds: 754, code: '0x887A0005', stats: stats3, cause: CAUSES['gpu-removed'].cause },
    { id: stamp(74 * 3600), kind: 'game', start: ago(74 * 3600), bytes: 4.4e6, how: 'stopped', seconds: 3905, code: '1', stats: stats2, cause: null },
    { id: stamp(98 * 3600), kind: 'game', start: ago(98 * 3600), bytes: 0.01e6, how: 'crashed', seconds: 1, code: '0xC0000135', stats: null, cause: CAUSES.vcrt.cause },
    { id: stamp(146 * 3600), kind: 'game', start: ago(146 * 3600), bytes: 2.0e6, how: 'unknown', seconds: 1840, code: null, stats: null, cause: null },
    // the first start: its pipelines compiled at the game's menu
    { id: stamp(170 * 3600), kind: 'game', start: ago(170 * 3600), bytes: 1.6e6, how: 'closed', seconds: 1460, code: '0', first: true, stats: figures(410, 29.1, 66.4, 33.7, 51.2, 140.3, 2210, 9.8), cause: null },
  ];

  var state = {
    version: '0.2.0',
    firstStart: false,
    release: true,
    missing: [],
    game: { set: true, version: '1.0.2.1', dir: 'D:\\Games\\SeriesX\\Copy', offered: false },
    paths: { cache: '%LOCALAPPDATA%\\larp\\cache', cacheFree: 812e9, cacheCustom: false },
    caches: { pipelines: null, shaders: null, dstorage: null, images: null, total: null, pipelinesDir: '', measuring: false, kept: true, error: '', note: '', measureError: '',
              measuredAt: null, links: 0, driveFree: 812e9, driveSize: 1.0e12, drive: 'C:', planning: false, moving: false },
    save: { bundled: true, earlier: false, here: true, importing: false, dir: '%LOCALAPPDATA%\\larpslop\\data\\7952987A\\saves',
            count: 4, latest: ago(3 * 3600), backups: 2, backingUp: false, autoBackups: 0, autoBackupError: '' },
    lastSession: null,
    busy: null,
    settings: { perfPanel: false, resolution: '', nativeUltrawide: false, console: 'series-x', seriesSBlocked: null, frameRate: '30', frameRateExtra: '', compileThreads: 'auto', compileThreadsOwn: 12, compileThreadsMost: 16,
                compileThreadsExtra: '', skipWhileCompiling: true, skipIntro: false, stretch: false,
                keepGameTaa: false, hasSpeedUps: true, speedUps: true, upscalers: { fsr: true, dlss: false, xess: true, xessFg: true },
                extra: '', lastTab: 'play', textSize: textSize },
    shortcut: { exists: true },
    compat: PCS.tested,
    extraNote: '',
    setupError: '',
    sessions: sessions,
    runningLog: null,
    update: { auto: true, cant: null, stage: 'newest', checking: false, applying: false, version: null, got: 0, of: 0, checked: ago(40),
              error: '', unsigned: null, updatedFrom: null },
  };
  // the updater (Update.cs): #update-ready (the pill), #update-dialog, #update-notes (the dialog with release notes), #update-running, #update-out (a folder it can't
  // write in), #updated (just put in place), #settings-about-<ready|downloading|error|out|source|off>
  var U = state.update;
  if (/^(update-(ready|dialog|notes|running)|settings-about-ready)$/.test(hash)) { U.stage = 'ready'; U.version = '0.2.1'; }
  // (#update-notes: the dialog with the release's notes, as long as a real release's)
  if (hash === 'update-notes') {
    U.notes = '## What’s new\n\n- **Frame-rate cap** of 40 fps in Settings, Display.\n- The Log keeps its lines on small laptop screens.\n' +
      '- Dialogs keep their buttons in view at every window size.\n- Import starts with a save that would replace a newer one switched off.\n\n' +
      '## Fixes\n\n- A quote in an Extra switch no longer leaves the window empty.\n- The first window opens above the taskbar at 150% and 200%.\n' +
      '- Keys are bound by their letter on QWERTZ and AZERTY keyboards.\n- A read-only old log no longer stops Play.\n- The external-link icon draws again.\n\n' +
      '## Known problems\n\n- RX 6000 cards can still hang after an hour on the first start. Turn on Crash data and send the log.\n' +
      '- XeSS frame generation is untested on Intel Arc.\n';
  }
  if (hash === 'update-out' || hash === 'settings-about-out') { U.stage = 'available'; U.version = '0.2.1'; U.cant = 'readonly'; }
  if (hash === 'updated') U.updatedFrom = '0.1.1';
  if (hash === 'settings-about-downloading') { U.stage = 'downloading'; U.version = '0.2.1'; U.got = 6.1e6; U.of = 15.3e6; }
  if (hash === 'settings-about-error') { U.stage = 'error'; U.error = 'no connection to GitHub'; }
  if (hash === 'settings-about-source') { U.cant = 'source'; U.stage = 'idle'; U.checked = null; }
  if (hash === 'settings-about-off') { U.auto = false; U.stage = 'idle'; U.checked = null; }
  // (Advanced while the update goes in: Play once dimmed, its reason under it)
  if (hash === 'settings-advanced-updating') { U.stage = 'ready'; U.version = '0.2.1'; U.applying = true; }

  // ---- importing saves: what the host's look and import say (made-up saves) ----
  var BACKUP = '%LOCALAPPDATA%\\larpslop\\save-backups\\20261206-141203';
  var FOUND = { type: 'saveScan', ok: true, kind: 'found', token: 'preview', zip: false, older: 1, looked: 14, cut: false,
    from: '%USERPROFILE%\\Downloads\\larp\\data\\7952987A\\saves',
    broken: ['SARC0002~f3a9b6e1a0577ffc: v3: file 1 of it is missing'],
    saves: [
      { name: 'SARC0015', display: '(Autosave) Chapter 3', when: '2026-12-06T12:58:33Z', bytes: 602368, encrypted: true, replaces: true,
        yours: '(Autosave) Chapter 2', yoursWhen: '2026-12-05T19:58:33Z' },
      { name: 'Player', display: 'Player', when: '2026-12-05T18:56:22Z', bytes: 4417, encrypted: false, replaces: true, yours: 'Player', yoursWhen: '2026-12-05T19:56:22Z' },
      { name: 'SARC0001', display: 'Imported save', when: '2026-11-27T13:43:07Z', bytes: 1180934, encrypted: false, replaces: false, yours: null, yoursWhen: null },
    ] };
  // the save manager: the player's saves, the backups the imports made
  var MINE = [
    { name: 'SARC0015', display: '(Autosave) Chapter 3', when: ago(3 * 3600), bytes: 602368, encrypted: false, version: 64 },
    { name: 'SARC0003', display: 'Before the heist', when: ago(26 * 3600), bytes: 598016, encrypted: false, version: 2 },
    { name: 'Player', display: 'Player', when: ago(26 * 3600 + 60), bytes: 4417, encrypted: false, version: 9 },
    { name: 'SARC0001', display: 'Imported save', when: '2026-11-27T13:43:07Z', bytes: 1180934, encrypted: true, version: 1 },
  ];
  var BACKUPS = [
    { id: '20261206-141203', when: '2026-12-06T13:12:03Z', saves: [
      { name: 'SARC0015', display: '(Autosave) Chapter 2', when: '2026-12-05T19:58:33Z', bytes: 601088, encrypted: false, version: 58 },
      { name: 'Player', display: 'Player', when: '2026-12-05T19:56:22Z', bytes: 4417, encrypted: false, version: 7 }] },
    { id: '20261201-221540', when: '2026-12-01T21:15:40Z', saves: [
      { name: 'SARC0001', display: 'First night', when: '2026-11-30T23:02:11Z', bytes: 1179648, encrypted: false, version: 3 }] },
  ];
  var NONE = { type: 'saveScan', ok: false, kind: 'none', token: 'preview', zip: false, older: 0, looked: 37, cut: false, saves: [],
    from: '%USERPROFILE%\\Desktop\\save from the chat', broken: ['SARC0001~f3a9b5e1a0576e49: v1: its manifest file is missing'] };
  var SCAN_ERROR = { type: 'saveScan', ok: false, kind: 'error', zip: true, from: '%USERPROFILE%\\Downloads\\saves.zip',
    words: 'This ZIP can’t be read. It may be damaged or not really a ZIP. Extract it with another program, then choose the folder.',
    details: 'LARPSLOP 0.2.2, importing saves\nFrom: %USERPROFILE%\\Downloads\\saves.zip\nStep: opening the ZIP\n' +
             'Error: InvalidDataException 0x80131501: End of Central Directory record could not be found.\nResult: nothing was changed' };
  var IMPORT_ERROR = { type: 'saveImport', ok: false, kind: 'error', undone: true, backup: BACKUP,
    words: 'A file is in use by another program. Close the game and any other copy of larp.exe, then try again.',
    details: 'LARPSLOP 0.2.2, importing saves\nFrom: %USERPROFILE%\\Downloads\\larp\\data\\7952987A\\saves\n' +
             'Step: moving your SARC0015 "(Autosave) Chapter 2" to the backups\n' +
             'Error: IOException 0x80070020: The process cannot access the file because it is being used by another process.\n' +
             'Result: nothing was changed, your saves are as they were' };

  // ---- the keyboard and the mouse: the game's settings file as Controls.cs reads it (the contract's tables) ----
  var ACTIONS = [
    'forward|pc|foot|Move forward|W', 'back|pc|foot|Move back|S', 'left|pc|foot|Move left|A',
    'right|pc|foot|Move right|D', 'sprint|pc|foot|Run, again to sprint|Shift', 'jump|pc|foot|Jump, climb|Space',
    'crouch|pc|foot|Crouch|Ctrl, X', 'shoot|pc|foot|Shoot|LMB', 'aim|pc|foot|Aim|RMB',
    'interact|pc|foot|Interact|E', 'cover|pc|foot|Cover|Q', 'camera|pc|foot|Camera (hold)|V',
    'swap_weapon|pc|aiming|Swap weapon (while aiming)|WheelUp, WheelDown', 'accelerate|pc|driving|Accelerate|W', 'brake|pc|driving|Brake, reverse|S',
    'steer_left|pc|vehicle|Steer left|A', 'steer_right|pc|vehicle|Steer right|D', 'lean_forward|pc|driving|Lean forward|Shift',
    'lean_back|pc|driving|Lean back|Ctrl', 'handbrake|pc|vehicle|Handbrake|Space', 'vehicle_shoot|pc|vehicle|Shoot from the vehicle|LMB',
    'sidearm|pc|vehicle|Draw a sidearm|RMB', 'horn|pc|vehicle|Horn, nitrous|E', 'radio|pc|vehicle|Radio (hold)|Q',
    'headlights|pc|vehicle|Headlights|H', 'duck|pc|vehicle|Duck|X', 'vehicle_camera|pc|vehicle|Camera (hold)|V',
    'fly_nose_down|pc|flying|Aircraft: nose down|W', 'fly_nose_up|pc|flying|Aircraft: nose up|S',
    'fly_throttle|pc|flying|Aircraft: throttle|Shift', 'fly_brake|pc|flying|Aircraft: brake|Ctrl',
    'map_up|pc|map|Pan map up|W', 'map_down|pc|map|Pan map down|S', 'map_left|pc|map|Pan map left|A', 'map_right|pc|map|Pan map right|D',
    'map_zoom_in|pc|map|Zoom map in|WheelUp, LMB', 'map_zoom_out|pc|map|Zoom map out|WheelDown, RMB',
    'map_next_tab|pc|map|Next menu tab|Q', 'map_recenter|pc|map|Recenter map|Shift',
    'enter_exit|pc|both|Get in, get out|F', 'switch_mode|pc|both|Switch on-foot/vehicle keys|CapsLock', 'reload|pc|both|Reload, melee|R',
    'zoom|pc|both|Zoom (while aiming)|MMB', 'focus|pc|both|Focus mode (L3 + R3)|none', 'look_behind|pc|both|Look behind (hold)|C', 'loadout|pc|both|Loadout (hold), holster|Tab',
    'detonate|pc|both|Detonate|G', 'partner_menu|pc|both|Partner menu (hold)|Alt', 'hud|pc|both|HUD and objective|Z',
    'map|pc|both|Map|M, P', 'pause|pc|both|Pause|Esc', 'accept|pc|both|Menus: accept|Enter',
    'menu_back|pc|both|Menus: back|Backspace', 'phone_up|pc|both|Phone, D-pad up|Up', 'phone_down|pc|both|Phone, D-pad down|Down',
    'phone_left|pc|both|Phone, D-pad left|Left', 'phone_right|pc|both|Phone, D-pad right|Right',
    'rs_up|pc|both|Right stick up|I', 'rs_down|pc|both|Right stick down|K', 'rs_left|pc|both|Right stick left|J', 'rs_right|pc|both|Right stick right|L',
    'pad_a|pad|both|A|Enter',
    'pad_b|pad|both|B|Backspace', 'pad_x|pad|both|X|X', 'pad_y|pad|both|Y|Y',
    'pad_lb|pad|both|LB|Q', 'pad_rb|pad|both|RB|E', 'pad_lt|pad|both|LT|Z',
    'pad_rt|pad|both|RT|C', 'pad_menu|pad|both|Menu|Esc', 'pad_view|pad|both|View|Tab',
    'pad_up|pad|both|D-pad up|Up', 'pad_down|pad|both|D-pad down|Down', 'pad_left|pad|both|D-pad left|Left',
    'pad_right|pad|both|D-pad right|Right', 'pad_ls_up|pad|both|Left stick up|W', 'pad_ls_down|pad|both|Left stick down|S',
    'pad_ls_left|pad|both|Left stick left|A', 'pad_ls_right|pad|both|Left stick right|D', 'pad_rs_up|pad|both|Right stick up|I',
    'pad_rs_down|pad|both|Right stick down|K', 'pad_rs_left|pad|both|Right stick left|J', 'pad_rs_right|pad|both|Right stick right|L',
    'pad_focus|pad|both|Focus mode (L3 + R3)|none', 'pad_l3|pad|both|Left stick click|F', 'pad_r3|pad|both|Right stick click|H',
  ];
  // (each key name as shown, where it is not its own name)
  var SHOWN = {
    RShift: 'Right Shift', RCtrl: 'Right Ctrl', RAlt: 'Right Alt', CapsLock: 'Caps Lock', PageUp: 'Page Up', PageDown: 'Page Down',
    Num0: 'Num 0', Num1: 'Num 1', Num2: 'Num 2', Num3: 'Num 3', Num4: 'Num 4', Num5: 'Num 5',
    Num6: 'Num 6', Num7: 'Num 7', Num8: 'Num 8', Num9: 'Num 9', NumMultiply: 'Num *', NumAdd: 'Num +',
    NumSubtract: 'Num -', NumDecimal: 'Num .', NumDivide: 'Num /', Semicolon: ';', Equals: '=', Comma: ',',
    Minus: '-', Period: '.', Slash: '/', Backquote: '`', LBracket: '[', Backslash: '\\',
    RBracket: ']', Quote: '\'', LMB: 'Left mouse', RMB: 'Right mouse', MMB: 'Middle mouse', Mouse4: 'Mouse 4',
    Mouse5: 'Mouse 5', WheelUp: 'Wheel up', WheelDown: 'Wheel down',
  };
  function controls() {
    return { layout: 'pc', mouseLook: true, rawMouse: true, sensitivity: 1, invert: false, steeringEase: '200', throttleEase: 'off', prompts: 'auto', movingShadows: false, firstPerson: false, vehicleCamera: 'auto', shown: SHOWN, running: false, mouseSwapped: false, error: null, read: 1,
             actions: ACTIONS.map(function (r) { var p = r.split('|'), k = p[4] === 'none' ? [] : p[4].split(', '); return { id: p[0], layout: p[1], mode: p[2], label: p[3], keys: k.slice(), def: k }; }) };
  }
  state.controls = controls();
  var CTL = state.controls;
  function action(id) { return CTL.actions.filter(function (a) { return a.id === id; })[0]; }
  // larp's picture settings in the same file (Controls.cs Picture)
  var PICTURE = ['upscaler', 'upscaler_mode', 'upscaler_sharpening', 'frame_generation', 'frame_generator', 'texture_detail', 'motion_blur', 'gamma'];

  // ---- the states ----
  var drawerOf = {}, drawerOpts = {};
  if (hash.indexOf('settings') === 0) {
    drawerOf[hash] = 'settings';
    var cat = hash.split('-')[1] || 'game';
    drawerOpts = { cat: cat === 'earlier' ? 'game' : cat };
  }
  if (hash.indexOf('log') === 0) drawerOf[hash] = 'log';
  if (hash === 'log-crash') drawerOpts = { id: sessions[1].id };
  if (hash === 'log-big') drawerOpts = { id: sessions[0].id };
  if (hash === 'log-cap60') drawerOpts = { id: sessions[2].id };
  if (hash.indexOf('pc-') === 0) drawerOf[hash] = 'pc';
  // (System information opened from Settings, Advanced, View; -closed: then closed again, Settings back with View focused)
  if (hash.indexOf('pc-over-settings') === 0) { drawerOf[hash] = 'settings'; drawerOpts = { cat: 'advanced' }; }
  var running = null;
  if (hash === 'settings-earlier') { state.save.earlier = true; state.save.here = false; }
  // the game run as a Series S (Display, Advanced graphics)
  if (hash === 'settings-display-s' || hash === 'pc-laptop-s') state.settings.console = 'series-s';
  // no FSR beside larp.exe (nor DLSS): the Series S can't draw, so it can't be picked
  if (hash === 'settings-display-nos' || hash === 'pc-laptop-nos') state.settings.seriesSBlocked = 'The fsr folder that comes with LARPSLOP isn’t next to larp.exe. Download LARPSLOP again.';
  // importing saves: the steps over Settings, Game
  if (hash.indexOf('import') === 0 || hash.indexOf('saves-') === 0) { drawerOf[hash] = 'settings'; drawerOpts = { cat: 'game' }; }
  if (hash === 'saves-manage-empty') { state.save.count = 0; state.save.latest = null; state.save.backups = 1; }
  if (hash === 'settings-caches' || hash === 'clear' || hash === 'clear-shaders' || hash === 'clear-pipelines') { state.caches.pipelines = 6.9e9; state.caches.shaders = 3.9e9; }
  // the caches measured (a stream cache of 0 bytes says so), being moved, a move's confirm and a move refused
  if (hash.indexOf('move-') === 0 || hash.indexOf('old-caches') === 0) { drawerOf[hash] = 'settings'; drawerOpts = { cat: 'caches' }; }
  if (hash === 'settings-caches' || hash === 'settings-caches-zero' || hash === 'settings-caches-moving' || hash === 'settings-caches-elsewhere' ||
      hash.indexOf('move-') === 0 || hash.indexOf('old-caches') === 0) {
    state.caches.pipelines = 6.9e9; state.caches.shaders = 3.9e9; state.caches.dstorage = hash === 'settings-caches-zero' ? 0 : 21.4e9; state.caches.images = 0.41e9;
    state.caches.total = state.caches.pipelines + state.caches.shaders + state.caches.dstorage + state.caches.images; state.caches.measuredAt = ago(40);
  }
  // the pipeline cache in a folder LARP_PIPELINE_CACHE_DIR names: measured there, not cleared from here
  if (hash === 'settings-caches-elsewhere') { state.caches.pipelinesDir = 'D:\\LarpPipelines'; state.settings.extra = 'LARP_PIPELINE_CACHE_DIR=D:\\LarpPipelines'; }
  // (Change folder done: the old folder's caches, offered)
  if (hash.indexOf('old-caches') === 0) state.paths = { cache: 'E:\\LarpCache', cacheFree: 1.62e12, cacheCustom: true };
  if (hash === 'settings-caches-moving' || hash === 'settings-game-moving' || hash === 'moving' || hash === 'move-stopped') {
    state.caches.moving = true;
    state.busy = { stage: 'moving', since: ago(30), what: 'caches', step: 'copying', done: 11.2e9, of: state.caches.total || 32.2e9, to: 'E:\\LarpCache' };
  }
  // the last automatic backup failed (AutoSaves' words), and Play refused for it
  var BACKUP_FAILED = 'Automatic backup failed. The drive is full. Check Settings \u2192 Game \u2192 Automatic backups before retrying.';
  if (hash === 'settings-game-backup-error' || hash.indexOf('failed-backup') === 0) { state.save.autoBackups = 3; state.save.autoBackupError = BACKUP_FAILED; }
  if (hash.indexOf('failed-backup') === 0) state.lastSession = { ok: false, how: 'backup', text: BACKUP_FAILED, missing: null, at: ago(20), stats: null, cause: null };
  if (hash === 'saves-backup-moving') {
    state.caches.moving = true;
    state.busy = { stage: 'moving', since: ago(30), what: 'caches', step: 'copying', done: 11.2e9, of: 32.2e9, to: 'E:\\LarpCache' };
  }
  // Windows 10 1909: its own D3D12 can't tell the shader model past 6.5, the mesh shaders or the barriers
  if (hash === 'pc-1909') {
    state.compat = compat({
      gpu: gpu('ok', ['wave32', 'sm-unknown', 'mesh-unknown', 'barriers-unknown'], 'NVIDIA GeForce RTX 3060', '0x10de', '0x2504', { oldWindows: true, shaderModel: '6.5' }),
      cpu: INTEL,
      vram: row('vram', 'ok', [], { gb: 12 }),
      os: row('os', 'ok', ['win10-untested'], { build: 18363, product: 'Windows 10 Pro', displayVersion: '1909', win11: false, is64: true }),
      disk: row('disk', 'ok', [], { freeGb: 412.3, cacheFreeGb: 412.3, kept: false }),
    });
  }
  if (drawerOpts.cat === 'caches') drawerOpts.cat = 'advanced';
  if (hash === 'settings-advanced-xt' || hash === 'settings-advanced-safe') {
    state.compat = compat({
      gpu: gpu('ok', ['rdna-untested'], 'AMD Radeon RX 7900 XT', '0x1002', '0x744c'),
      vram: row('vram', 'ok', [], { gb: 20 }),
    });
    state.settings.hasRx7900Xt = true;
    if (hash === 'settings-advanced-safe') state.settings.rx7900XtTuning = true;
  }
  if (hash === 'settings-advanced-note') {
    state.settings.extra = '# for a driver crash before the menu\nLARP_PIPELINE_WORKERS=1\nLARP_FRAME_RATE=120\nLARP_SHADER_OPT=3';
    state.extraNote = 'Not passed on: LARP_FRAME_RATE: the frame rate is a whole number from 1 to 60. LARP_SHADER_OPT changes the shader cache: ' +
                      'the next start compiles every pipeline again (about 15 min).';
  }
  if (hash === 'settings-display-extra') { state.settings.frameRate = '60'; state.settings.extra = 'LARP_FRAME_RATE=50'; state.settings.frameRateExtra = '50'; }
  if (hash === 'settings-display-more') { state.settings.skipIntro = true; CTL.firstPerson = true; }
  // frame generation saved at 4x: with FSR alone 3x and 4x can't be picked and the note says the game runs 2x (the
  // setting kept); with DLSS frame generation's model on an RTX card all four can be, and both generators are offered
  if (hash === 'settings-display-fsr4') {
    state.settings.upscalers = { fsr: true, dlss: false, xess: true, dlssFg: false };
    state.settings.fsrVersion = '4';
    CTL.picture = { upscaler: 'fsr' };
    sessions[0].fsr = 'FSR 4.1.2';
  }
  if (hash === 'settings-display-fg') { state.settings.upscalers = { fsr: true, dlss: false, xess: true, dlssFg: false }; CTL.picture = { frame_generation: '4x' }; }
  if (hash === 'settings-display-fg-dlss') { state.settings.upscalers = { fsr: true, dlss: true, xess: true, dlssFg: true }; CTL.picture = { frame_generation: '4x' }; }
  // FSR 4 upscaling with XeSS frame generation picked on an RDNA 3 card without DLSS: the generator row is offered for
  // XeSS's runtime alone (libxess_fg.dll and libxell.dll in xess\)
  if (hash === 'settings-display-fg-xess') {
    state.settings.upscalers = { fsr: true, dlss: false, xess: true, dlssFg: false, xessFg: true };
    state.settings.fsrVersion = '4';
    CTL.picture = { upscaler: 'fsr', frame_generation: '2x', frame_generator: 'xess' };
  }
  // the most compile threads picked, or those the memory fits; and a count the Extra switches set over it
  if (hash === 'settings-caches-memory') { state.settings.compileThreads = 'memory'; state.caches.pipelines = 6.9e9; state.caches.shaders = 3.9e9; }
  if (hash === 'settings-caches-max' || hash === 'settings-caches-extra') { state.settings.compileThreads = 'max'; state.caches.pipelines = 6.9e9; state.caches.shaders = 3.9e9; }
  if (hash === 'settings-caches-extra') { state.settings.extra = 'LARP_PIPELINE_WORKERS=1'; state.settings.compileThreadsExtra = '1'; }
  if (hash === 'log-empty') state.sessions = [];
  if (hash === 'settings-controls-pad') CTL.layout = 'pad';
  if (hash === 'settings-controls-conflict') {
    action('shoot').keys = ['Space']; action('cover').keys = ['Mouse4'];
    CTL.sensitivity = 1.35; CTL.invert = true; CTL.steeringEase = '300'; CTL.prompts = 'playstation';
  }
  if (hash === 'settings-controls-nomouse') CTL.mouseLook = false;
  // (Display and Advanced while the game runs: the line at the top of the pane says why their options are dimmed)
  if (hash === 'settings-controls-running' || hash === 'settings-display-running') CTL.running = true;
  if (hash === 'settings-controls-error') {
    CTL.error = { kind: 'write', detail: 'The process cannot access the file \'%LOCALAPPDATA%\\larpslop\\data\\7952987A\\settings.ini\' because it is being used by another process.' };
  }

  if (hash.indexOf('first') === 0) {
    state.firstStart = true;
    state.shortcut.exists = false;
    state.sessions = [];
    state.compat = PCS.should;
    state.caches.kept = false;
    state.save.earlier = hash === 'first-offered';
    state.save.here = false;
    if (hash === 'first-start' || hash === 'first-wrong') state.game = { set: false, offered: false };
    // (the game an earlier launcher ran, offered: another can be chosen before it is kept)
    if (hash === 'first-offered') state.game.offered = true;
    if (hash === 'first-wrong') state.setupError = 'The game\u2019s executable is not in that folder or the two levels under it.';
  }
  if (hash === 'checking' || hash === 'pc-checking') state.compat = PCS.checking;
  if (hash === 'rechecking') { state.compat = JSON.parse(JSON.stringify(PCS.should)); state.compat.state = 'checking'; }
  if (hash === 'cant-run' || hash === 'pc-cant') state.compat = PCS.cant;
  if (hash === 'cant-fixable') state.compat = PCS.fixable;
  if (hash === 'should') state.compat = PCS.should;
  if (hash === 'pc-should' || hash === 'pc-should-1024') state.compat = PCS.shouldMock;
  if (hash === 'pc-laptop' || hash === 'pc-laptop-s' || hash === 'pc-laptop-nos') state.compat = PCS.laptop;
  // (#ready-notes: the same PC on the home screen, with Smart App Control on too: the line under Play counts the notes)
  if (hash === 'pc-more' || hash === 'ready-notes') {
    state.compat = JSON.parse(JSON.stringify(PCS.shouldMore));
    state.compat.rows.splice(state.compat.rows.length - 1, 0, row('commit', 'warn', ['pagefile-small'], { commitGb: 40, managed: false }));
    if (hash === 'ready-notes') state.compat.rows.splice(state.compat.rows.length - 1, 0, row('sac', 'warn', ['sac-on'], { state: 1 }));
    var os = state.compat.rows.filter(function (r) { return r.id === 'os'; })[0];
    os.status = 'warn'; os.reason = 'no-media'; os.reasons = ['no-media', 'win10-untested'];
  }
  // (#cant-vcrt: the one thing that stops the game has its fix here: the fix takes Play's place)
  if (hash === 'cant-vcrt') state.compat = PCS.fixableVc;
  // (#cant-sm66: a card whose driver reports too old a shader model, the one thing missing; a DirectX 12 Ultimate card,
  // so its driver; #cant-sm66-other: the same on a card of no family the page knows)
  if (hash === 'cant-sm66') state.compat = compat({ gpu: gpu('fail', ['no-sm66'], 'AMD Radeon RX 6600', '0x1002', '0x73ff', { shaderModel: '6.5' }) });
  if (hash === 'cant-sm66-other') state.compat = compat({ gpu: gpu('fail', ['no-sm66'], 'NVIDIA GeForce GTX 1660 SUPER', '0x10de', '0x21c4', { shaderModel: '6.5' }) });
  // (#cant-three: three things stop the game, the old PC's two and the Visual C++ runtime missing)
  if (hash === 'cant-three') {
    state.compat = JSON.parse(JSON.stringify(PCS.cant));
    state.compat.rows = state.compat.rows.map(function (r) { return r.id === 'vcrt' ? PCS.fixable.rows.filter(function (x) { return x.id === 'vcrt'; })[0] : r; });
  }
  // (#pc-over-settings: System information opened from Settings, Advanced; closing it goes back there)
  if (hash.indexOf('pc-over-settings') === 0) state.compat = PCS.shouldMock;
  if (hash === 'pc-extras') state.compat = PCS.extras;
  if (hash === 'pc-fixable') state.compat = PCS.fixableVc;
  if (hash === 'pc-fixable-two') state.compat = PCS.fixable;
  if (hash === 'pc-win10') state.compat = PCS.win10;
  if (hash === 'pc-rdna2') state.compat = PCS.rdna2;
  if (hash === 'pc-rdna4') state.compat = PCS.rdna4;
  if (hash === 'pc-files') { state.compat = PCS.files; state.missing = ['D3D12\\D3D12Core.dll', 'shader-replace']; }
  if (hash === 'pc-rechecking') { state.compat = JSON.parse(JSON.stringify(PCS.shouldMock)); state.compat.state = 'checking'; }
  // a PC other than the tested one, the way it is the first time: nothing played, no pipelines kept yet
  if (hash.indexOf('pc-') === 0 && hash !== 'pc-tested') { state.sessions = []; state.caches.kept = false; }
  if (hash === 'should-warn') state.compat = PCS.shouldWarn;
  if (hash === 'pc-unknown') state.compat = PCS.unknown;
  if (hash === 'norelease') {
    state.release = false; state.compat = PCS.nolarp;
    state.lastSession = { ok: false, how: 'norelease', text: 'larp.exe is not beside this launcher', missing: null, at: ago(2), stats: null, cause: null };
  }
  if (hash === 'nofiles') {
    state.missing = ['D3D12\\D3D12Core.dll', 'shader-replace']; state.compat = PCS.files;
    state.lastSession = { ok: false, how: 'nofiles', text: 'not beside larp.exe: D3D12\\D3D12Core.dll, shader-replace', missing: state.missing, at: ago(2), stats: null, cause: null };
  }
  if (hash === 'larptree') {
    state.paths = { cache: 'D:\\src\\larp\\target\\cache', cacheFree: 412e9, cacheCustom: true };
    state.lastSession = { ok: false, how: 'larptree', text: 'the cache or data folder is inside larp\'s source folder D:\\src\\larp', missing: null, at: ago(2), stats: null, cause: null };
  }
  if (hash === 'clearing') state.busy = { stage: 'clearing', since: ago(2), what: 'pipelines' };

  // the game on its way: larp.exe started, its count of pipelines (Progress in the host), the title's input
  function live(since, first) {
    running = stamp(since);
    state.runningLog = running;
    state.sessions = [{ id: running, kind: 'game', start: ago(since), bytes: 0.2e6, how: 'running' }].concat(sessions);
    return { since: ago(since), first: first, log: running };
  }
  if (hash === 'starting' || hash === 'starting-first') {
    state.busy = live(3, hash === 'starting-first');
    state.busy.stage = 'starting';
    if (hash === 'starting-first') state.caches.kept = false;
  }
  // the first start: the title creates its pipelines in its first seconds, the count climbs, no rate yet
  if (hash === 'compiling-early') {
    state.caches.kept = false;
    state.busy = live(9, true);
    state.busy.stage = 'compiling';
    state.busy.compile = { made: 312, of: 41877, held: true, began: ago(4), at: ago(0.4), rate: null };
  }
  if (hash === 'compiling' || hash === 'log-compiling') {
    state.caches.kept = false;
    state.busy = live(250, true);
    state.busy.stage = 'compiling';
    state.busy.compile = { made: 21400, of: 58003, held: true, began: ago(238), at: ago(0.5), rate: 89.6 };
  }
  // the title has its input; after Start, the batch of its render phases on the loading screen (the launcher is minimised)
  if (hash === 'second-batch') {
    state.caches.kept = false;
    state.busy = live(760, true);
    state.busy.stage = 'running';
    state.busy.since = ago(110);
    state.busy.compile = { made: 9800, of: 23512, held: false, began: ago(108), at: ago(0.4), rate: 89.1 };
  }
  if (hash === 'running' || hash === 'log-following' || hash === 'settings-caches-running' || hash === 'settings-controls-running' || hash === 'stop' ||
      hash === 'update-running' || hash === 'settings-display-running' || hash === 'settings-advanced-running') {
    state.busy = live(42 * 60, false);
    state.busy.stage = 'running';
    state.busy.since = ago(42 * 60 - 31);
  }
  if (hash === 'ended') state.lastSession = { ok: true, how: 'closed', code: '0', seconds: 2710, log: sessions[0].id, at: ago(20), stats: stats, cause: null };
  // (#crash-details: the card crash's "What happened and what to try")
  var crash = hash === 'crash' || hash === 'crash-details' ? 'gpu-removed' : hash.indexOf('crash-') === 0 ? hash.slice(6) : null;
  if (crash && CAUSES[crash]) {
    // (the list's crashed session is this one, so its log says the same)
    var c = CAUSES[crash];
    sessions[1].code = c.code; sessions[1].seconds = c.seconds; sessions[1].cause = c.cause; sessions[1].stats = c.seconds >= 600 ? stats3 : null;
    state.lastSession = { ok: false, how: 'crashed', code: c.code, seconds: c.seconds, log: sessions[1].id, at: ago(20), stats: sessions[1].stats, cause: c.cause };
  }
  if (crash === 'code') state.lastSession = { ok: false, how: 'crashed', code: '0xC0000005', seconds: 1388, log: sessions[1].id, at: ago(20), stats: stats3, cause: null };
  if (hash === 'failed') {
    state.lastSession = { ok: false, how: 'failed', text: 'the game could not be started: The system cannot find the file specified', missing: null, at: ago(20), stats: null, cause: null };
  }

  // ---- a made-up log for each session, of the size and the kinds of lines a real one has, in larp.exe's formats ----
  var FIRST = 58003, SECOND = 23512, KEPT = FIRST + SECOND;
  function fakeLog(id) {
    var x = sessions.filter(function (s) { return s.id === id; })[0] || state.sessions.filter(function (s) { return s.id === id; })[0] || { how: 'running', seconds: 2520 };
    var t0 = Date.parse(x.start || ago(42 * 60));
    var b = state.busy && state.busy.log === id ? state.busy : null;
    var first = b ? !!b.first : !!x.first;
    function at(s) { return new Date(t0 + s * 1000).toISOString().replace('Z', '123Z'); }
    // tracing's format: the time, the level in five places, the target, the message, then the fields
    function ln(s, lv, target, msg) { return at(s) + ' ' + ('     ' + lv).slice(-5) + ' ' + target + ': ' + msg; }
    var make = 'larp_gpu::pipeline::make', host = 'larp_gpu::host';
    // (a past session's cap from its figures; the running one's from the settings)
    var cap = (x.stats && x.stats.cap) || +(b ? state.settings.frameRateExtra || state.settings.frameRate : 30) || 30;
    var lines = ['# LARPSLOP launcher 0.1; switches: LARP_FRAME_RATE=' + cap + ' LARP_LOG=info LARP_PIPELINE_PROGRESS=1 LARP_PLAIN_SAVES=1' +
                   (hash === 'settings-advanced-note' ? ' LARP_PIPELINE_WORKERS=1' : ''),
                 '> larp.exe run "D:\\Games\\SeriesX\\Copy\\game.exe" --execute --console series-x   (' + at(0).slice(0, 19).replace('T', ' ') + ')'];
    // (stopped by Windows' loader before larp.exe said anything)
    if (x.cause && /^(vcrt|os)$/.test(x.cause.id)) return lines.concat([endLine(x, t0)]);
    lines.push('title          7952987A, storage %LOCALAPPDATA%\\larpslop\\data\\7952987A\\storage (2048 MB)');
    lines.push('settings       %LOCALAPPDATA%\\larpslop\\data\\settings.txt: every option at default (the title\'s own values); fixed by the environment: frame_rate=' + cap +
               ' (LARP_FRAME_RATE)');
    if (b && b.stage === 'starting') return lines;
    lines.push('bound          game.exe: 1214 hle, 352 host, 18 title, 0 missing');
    lines.push(ln(0.8, 'INFO', host, 'host device: wave lanes min=32 max=64'));
    lines.push(ln(0.9, 'INFO', host, 'host device: D3D12 device made'));
    lines.push(ln(1.1, 'INFO', host, 'host device: mesh shaders supported=true'));
    var t = 2;
    if (first) {
      // the first start: the title creates its pipelines at its menu in its first seconds, held there until every one
      // is made (about 15 min on the tested PC)
      var upto = b && b.stage === 'compiling' ? b.compile.made : FIRST, step = 450;
      for (var m = 0; m < upto; m += step) {
        lines.push(ln(t, 'INFO', make, 'pipelines: ' + m + ' of ' + (m === 0 ? 14200 : FIRST) + ' made, the title held at its menu'));
        t += step / 89.6;
      }
      if (b && b.stage === 'compiling') return lines;
      lines.push(ln(t, 'INFO', make, 'pipelines: every queued one is made, the title gets its input made=' + FIRST));
      // after Start: the batch of its render phases on the loading screen
      var upto2 = b && b.stage === 'running' && b.compile ? b.compile.made : SECOND;
      for (var n = 1200; n < upto2; n += 1200) { t += 1200 / 89.1; lines.push(ln(t, 'INFO', make, 'pipelines: ' + n + ' of ' + SECOND + ' made')); }
      if (b && b.compile) return lines;
      lines.push(ln(t + 2, 'INFO', make, 'pipelines: ' + SECOND + ' of ' + SECOND + ' made, the batch is done'));
      lines.push(ln(t + 2.1, 'INFO', make, 'pipelines: the title\'s render phases are built, it was held until every queued pipeline was made queued_at_its_start=' + SECOND +
                                         ' ms=264000'));
      t += 3;
    } else {
      lines.push(ln(1.6, 'INFO', make, 'pipelines: those of the title\'s creations in earlier runs are queued listed=' + KEPT + ' queued=' + KEPT +
                                       ' quad_mask_variants=6924 their_target_sets=2 without_a_stored_shader=0 ms=812'));
      lines.push(ln(4.2, 'INFO', make, 'pipelines: every queued one is made, the title gets its input made=' + KEPT));
      t = 5;
    }
    if (x.cause && /^(oldgpu|nodevice|nomesh|version|files|error)$/.test(x.cause.id)) {
      lines.splice(4);
      if (x.cause.id === 'oldgpu' || x.cause.id === 'nodevice') lines.push(ln(0.9, 'ERROR', host, x.cause.line));
      else if (x.cause.id === 'nomesh') lines.push(ln(1.1, 'INFO', host, x.cause.line));
      else lines.push(x.cause.line);
      return lines.concat([endLine(x, t0)]);
    }
    // (a frame line every 5 s, the last before the end)
    var count = x.how === 'running' ? 500 : Math.max(0, Math.min(500, Math.floor(((x.seconds || 600) - t - 2) / 5)));
    for (var i = 0; i < count; i++) {
      var s = t + 5 * i, slow = i % 37 === 5;
      // (at the 30 cap mostly at it; at a higher one under it, as on the tested PC)
      var fps = cap === 30 ? (slow ? 24.8 : 29.6 + (i % 3) * 0.2) : (slow ? cap * 0.6 : cap * (0.7 + (i % 4) * 0.03)), ms = 1000 / fps;
      var t1 = function (k) { return (ms * k).toFixed(1); };
      lines.push(ln(s, 'INFO', host, fps.toFixed(1) + ' fps, ' + ms.toFixed(1) + ' ms/frame (17.8 ms preparing: copies 9.8 ms 25.9 MB; 0.2 ms on the GPU; 3.3 ms copying back 0.3 MB), ' +
                                     (5100 + (i * 131) % 4300) + ' draws/frame; dropped per frame: ' + (slow ? 214 : 0) + ' without a host pipeline (0 being made), 0 indirect executions'));
      lines.push(ln(s + 0.0001, 'INFO', host, 'times between presents over ' + Math.round(fps * 5) + ' frames: shortest ' + t1(0.9) + ' ms, median ' + t1(slow ? 0.9 : 1.0) +
                                             ', 95th percentile ' + t1(slow ? 1.45 : 1.2) + ', 99th ' + t1(slow ? 2.2 : 1.45) + ', longest ' + t1(slow ? 3.5 : 1.55) +
                                             '; change from one to the next: median 0.4 ms, 95th percentile 6.1, largest 30.2'));
      if (i === 3) lines.push(ln(s + 0.2, 'WARN', 'larp_hle::modules::gameinput', 'input: reading callbacks are never called'));
    }
    if (x.how === 'crashed' && x.cause) {
      if (x.cause.id === 'gpu-removed') lines.push(ln(x.seconds - 1, 'ERROR', host, GPU_WHAT));
      if (x.cause.line) lines.push(x.cause.line);
      if (x.cause.id === 'panic') lines.push('index out of bounds: the len is 4 but the index is 4');
    }
    if (x.how === 'closed') lines.push('title exited with 0');
    if (x.how !== 'running' && x.how !== 'unknown') lines.push(endLine(x, t0));
    return lines;
  }
  // the launcher's end line (Sessions.Footer)
  function endLine(x, t0) {
    var f = x.stats, c = x.cause;
    var tail = f ? '; play ' + f.playSeconds + '; fps ' + f.fpsAvg + '; cap ' + f.cap + '; at-cap ' + f.atCapPct + '; median ' + f.median + '; p99 ' + f.p99 + '; longest ' + f.longest +
                   '; dropped ' + f.droppedMax + '; dropped-pct ' + f.droppedPct + '; frames ' + f.frames + '; card ' + f.card : '; stats none';
    tail += c ? '; cause ' + c.id + (c.reason ? '; reason ' + c.reason : '') + (c.module ? '; module ' + c.module : '') + (c.line ? '; line ' + c.line : '') : '; cause none';
    return '# LARPSLOP: ended ' + new Date(t0 + x.seconds * 1000).toISOString() + ' after ' + x.seconds + ' s, code ' + x.code + ', ' + x.how + tail;
  }

  function post(m) { setTimeout(function () { window.LarpSlop.receive(JSON.parse(JSON.stringify(m))); }, 0); }

  // the host's reading of a long log, played: parts, acks, the drawer closed and opened again on it (resumed)
  var big = null, bigSeq = 0;
  function bigLog(id, resume) {
    if (resume && big && big.id === id) { big.closed = false; if (big.at < big.of) bigNext(); return; }
    big = { id: id, at: 0, of: 300000, seq: 0, closed: false, fresh: true };
    bigNext();
  }
  function bigNext() {
    if (!big || big.closed || big.at >= big.of) return;
    var lines = [], t0 = Date.parse(ago(42 * 60));
    for (var i = 0; i < 5000 && big.at < big.of; i++, big.at++) {
      var lv = big.at % 997 === 0 ? 'ERROR' : big.at % 101 === 0 ? ' WARN' : ' INFO';
      lines.push(new Date(t0 + big.at * 8).toISOString() + ' ' + lv + ' larp_gpu::host: frame ' + big.at + (big.at === 4242 ? ' ' + new Array(400).join('very long line ') : ''));
    }
    big.seq = ++bigSeq;
    post({ type: 'log', id: big.id, seq: big.seq, reset: big.fresh, end: big.at >= big.of, lines: lines });
    big.fresh = false;
  }
  function push() { post({ type: 'state', state: state }); }
  var moveTimer = 0;            // (the pretended move's copy, stopped by its Cancel)
  var exportTimer = 0, readTimer = 0, backupTimer = 0;   // (an export, a read of the saves, a backup: each its Cancel)

  window.LarpSlop.attachPreview(function (msg) {
    switch (msg.cmd) {
      case 'ready':
        push();
        var SB = window.LarpSlop;
        // (opened as by a click: no focus ring, as a mouse leaves none)
        if (drawerOf[hash]) setTimeout(function () { SB.openDrawer(drawerOf[hash], drawerOpts, true); }, 40);
        parts.forEach(function (x) {
          var m = /^focus=(.+)$/.exec(x);
          if (!m) return;
          setTimeout(function () {
            var el = document.querySelector('[data-key="' + m[1] + '"]');
            document.documentElement.classList.remove('cue-off');
            if (el) el.focus();
          }, 200);
        });
        // a key being changed: its box clicked (and F10 pressed for it); a key bound twice, scrolled to
        if (hash === 'settings-controls-capture' || hash === 'settings-controls-refused') setTimeout(function () {
          document.querySelector('[data-key="key-jump"]').click();
          if (hash === 'settings-controls-refused') setTimeout(function () { window.dispatchEvent(new KeyboardEvent('keydown', { code: 'F10', key: 'F10', keyCode: 0x79, bubbles: true, cancelable: true })); }, 60);
        }, 250);
        if (hash === 'settings-controls-conflict') setTimeout(function () {
          var row = document.querySelector('[data-key="key-shoot"]'), pane = row.closest('.spane');
          pane.scrollTop += row.getBoundingClientRect().top - pane.getBoundingClientRect().top - pane.clientHeight / 2;
        }, 250);
        // Open the same groups a player would use. Keep the original screenshot names.
        function expand(id) {
          var group = document.getElementById(id);
          group.open = true;
          group.scrollIntoView({ block: 'start' });
        }
        if (/^settings-caches|^move-/.test(hash)) setTimeout(function () { expand('cache-options'); }, 150);
        if (/^settings-display-(more|s|nos|fsr4|fg-xess)$/.test(hash)) setTimeout(function () { expand('advanced-graphics'); }, 150);
        if (hash === 'log-filtered') setTimeout(function () { SB.logView.filter('warn'); SB.logView.search('input'); }, 200);
        if (hash.indexOf('pc-over-settings') === 0) setTimeout(function () {
          document.querySelector('[data-key="system-info"]').focus();
          document.querySelector('[data-key="system-info"]').click();
          if (hash === 'pc-over-settings-closed') setTimeout(function () { document.querySelector('#d-pc [data-act="close"]').click(); }, 300);
        }, 250);
        if (hash === 'clear' || hash === 'clear-shaders') setTimeout(function () { SB.confirm('clearShaders'); }, 60);
        if (hash === 'clear-pipelines') setTimeout(function () { SB.confirm('clearPipelines'); }, 60);
        if (hash === 'move-confirm' || hash === 'move-refused' || hash === 'move-unfinished') setTimeout(function () { document.querySelector('[data-act="moveCaches"]').click(); }, 200);
        // a move stopped from its Cancel (in Settings); the old caches Change folder left, offered or only named; a command
        // that failed in the host; the details of a Play the automatic backup refused
        if (hash === 'move-stopped') setTimeout(function () { document.querySelector('[data-act="moveStop"]').click(); }, 300);
        if (hash === 'old-caches' || hash === 'old-caches-keep') setTimeout(function () {
          SB.receive({ type: 'oldCaches', state: 'offer', dir: '%LOCALAPPDATA%\\larp\\cache', bytes: 32.6e9, token: hash === 'old-caches' ? 'preview' : '', canDelete: hash === 'old-caches' });
        }, 300);
        if (hash === 'old-caches-failed') setTimeout(function () {
          SB.receive({ type: 'oldCaches', state: 'failed', dir: '%LOCALAPPDATA%\\larp\\cache',
                       words: 'Not all the old caches could be deleted. What is left in %LOCALAPPDATA%\\larp\\cache can be deleted by hand.' });
        }, 300);
        if (hash === 'host-error') setTimeout(function () { SB.receive({ type: 'error', cmd: 'pickCache', words: 'Windows didn’t allow it.' }); }, 200);
        if (hash === 'failed-backup-details' || hash === 'crash-details') setTimeout(function () { document.querySelector('[data-act="crashDetails"]').click(); }, 200);
        // (the slab's Game settings after the failed backup: Settings, Game, at its Automatic backups row)
        if (hash === 'failed-backup-settings') setTimeout(function () { document.querySelector('#s-actions [data-act="settingsGame"]').click(); }, 200);
        if (hash === 'log-compare') setTimeout(function () { document.querySelector('#d-log [data-act="logCompare"]').click(); }, 300);
        if (hash === 'stop') setTimeout(function () { SB.confirm('stopGame'); }, 60);
        if (hash === 'settings-advanced-safe') setTimeout(function () { document.querySelector('#d-settings [data-act="playSafe"]').click(); }, 300);
        // (after the pill's first 600 ms, when app.js takes no click on it)
        if (hash === 'update-dialog' || hash === 'update-notes') setTimeout(function () { document.querySelector('#upd [data-act="update"]').click(); }, 700);
        if (hash === 'export' || hash === 'export-failed' || hash === 'export-gone') setTimeout(function () { SB.exportLog(sessions[1].id); }, 60);
        if (hash === 'export-failed' || hash === 'export-gone') setTimeout(function () { document.getElementById('dlg-yes').click(); }, 120);
        if (hash === 'log-copy-failed') setTimeout(function () { document.querySelector('#d-log [data-act="logCopy"]').click(); }, 400);
        if (hash === 'export-wait' || hash === 'export-stopped') setTimeout(function () { SB.receive({ type: 'exporting' }); }, 60);
        if (hash === 'export-done') setTimeout(function () {
          SB.receive({ type: 'exported', ok: true, name: 'larpslop-log-20261202-2146.zip', folder: '%USERPROFILE%\\Desktop\\bug reports', bytes: 418304, hidden: true });
        }, 60);
        // importing saves: each step as the host tells it (once the drawer is open)
        var imp = { 'import-wait': { type: 'saveScan', state: 'looking' }, 'import-found': FOUND, 'import-none': NONE, 'import-error': SCAN_ERROR,
                    'import-done': { type: 'saveImport', ok: true, count: 3, replaced: 2, backup: BACKUP }, 'import-failed': IMPORT_ERROR }[hash];
        if (hash === 'import') setTimeout(function () { SB.importSaves(); }, 200);
        var sv = { 'saves-backup-wait': { type: 'saveBackup', state: 'saving' }, 'saves-backup-stopped': { type: 'saveBackup', state: 'saving' },
                   'saves-read-wait': { type: 'savesList', state: 'reading' }, 'saves-read-stopped': { type: 'savesList', state: 'reading' },
                   'saves-backup-moving': { type: 'saveBackup', ok: false, kind: 'moving' },
                   'saves-backup-done': { type: 'saveBackup', ok: true, count: 4, name: 'larpslop-saves-20261207-2215.zip', folder: '%USERPROFILE%\\Documents', bytes: 1893122 },
                   'saves-backup-failed': { type: 'saveBackup', ok: false, kind: 'error', words: 'The drive is full. Free some space and try again.',
                     details: 'LARPSLOP 0.3.9, backing up saves\nFrom: %USERPROFILE%\\Documents\\larpslop-saves-20261207-2215.zip\nStep: writing the ZIP\n' +
                              'Error: IOException 0x80070070: There is not enough space on the disk.\nResult: no ZIP was left behind; your saves are as they were' } }[hash];
        if (hash === 'saves-manage' || hash === 'saves-manage-empty' || hash === 'saves-manage-moving') setTimeout(function () { document.querySelector('[data-act="savesManage"]').click(); }, 200);
        if (sv) setTimeout(function () { SB.receive(JSON.parse(JSON.stringify(sv))); }, 200);
        if (imp) setTimeout(function () { SB.receive(JSON.parse(JSON.stringify(imp))); }, 200);
        // (a wait's Cancel pressed: the dialog closes, and the host's `stopped` answer shows nothing)
        if (hash === 'export-stopped' || hash === 'saves-read-stopped' || hash === 'saves-backup-stopped') setTimeout(function () { document.getElementById('dlg-no').click(); }, 500);
        break;
      // #log-big: 300 000 lines in parts of 5000, each sent once the page took the one before in (logAck), as the host does
      case 'logWatch':
        if (hash === 'log-big') { bigLog(msg.id, msg.resume); break; }
        post({ type: 'log', id: msg.id, reset: true, end: true, lines: fakeLog(msg.id) });
        break;
      case 'logAck': if (big && big.id === msg.id && +msg.seq === big.seq) bigNext(); break;
      case 'logClose': if (big) big.closed = true; break;
      case 'sessions': push(); break;
      case 'shortcut': state.shortcut.exists = !!msg.make; push(); break;
      // (the folder left: its caches offered for deleting, as the host's OfferOldCaches does once it measured them)
      case 'pickCache':
        state.paths = { cache: 'E:\\LarpCache', cacheFree: 1.62e12, cacheCustom: true }; state.caches.kept = false; push();
        setTimeout(function () { post({ type: 'oldCaches', state: 'offer', dir: '%LOCALAPPDATA%\\larp\\cache', bytes: 32.6e9, token: 'preview', canDelete: true }); }, 400);
        break;
      case 'defaultCache': state.paths = { cache: '%LOCALAPPDATA%\\larp\\cache', cacheFree: 812e9, cacheCustom: false }; state.caches.kept = true; push(); break;
      case 'oldCachesDelete':
        if (msg.token !== 'preview') break;
        state.busy = { stage: 'clearing', since: new Date().toISOString(), what: 'old' }; push();
        setTimeout(function () { state.busy = null; push(); post({ type: 'oldCaches', state: 'done', dir: '%LOCALAPPDATA%\\larp\\cache', words: '' }); }, 900);
        break;
      // the move's Cancel: the copy deleted, the caches where they were
      case 'moveCachesStop':
        if (!state.caches.moving) break;
        if (moveTimer) { clearInterval(moveTimer); moveTimer = 0; }
        setTimeout(function () {
          state.busy = null; state.caches.moving = false; push();
          post({ type: 'cacheMove', state: 'stopped', words: 'The move was stopped. Nothing was moved; the caches are where they were.', note: '' });
        }, 600);
        break;
      case 'importStop': setTimeout(function () { post({ type: 'saveScan', cancelled: true, stopped: true }); }, 300); break;
      // the export's and the read's Cancel, answered at once; the backup's once it stops between two files
      case 'exportStop': clearTimeout(exportTimer); post({ type: 'exported', ok: false, stopped: true }); break;
      case 'savesReadStop': clearTimeout(readTimer); post({ type: 'savesList', ok: false, stopped: true }); break;
      case 'backupStop':
        clearTimeout(backupTimer);
        setTimeout(function () { state.save.backingUp = false; push(); post({ type: 'saveBackup', ok: false, stopped: true }); }, 300);
        break;
      case 'sizes':
        // (the sizes there stay on show, dimmed, while they are measured again)
        state.caches.measuring = true; push();
        setTimeout(function () {
          var c = state.caches;
          c.measuring = false;
          if (c.pipelines == null) { c.pipelines = 6.9e9; c.shaders = 3.9e9; c.dstorage = 21.4e9; c.images = 0.41e9; }
          c.total = c.pipelines + c.shaders + (c.dstorage || 0) + (c.images || 0); c.measuredAt = new Date().toISOString();
          push();
        }, 700);
        break;
      case 'clearPipelines': case 'clearShaders': case 'clearDstorage':
        if (!msg.confirmed) break;
        var what = msg.cmd === 'clearPipelines' ? 'pipelines' : msg.cmd === 'clearShaders' ? 'shaders' : 'dstorage';
        state.busy = { stage: 'clearing', since: new Date().toISOString(), what: what }; push();
        setTimeout(function () {
          var c = state.caches;
          state.busy = null; c[what] = 0; if (what === 'pipelines') c.kept = false;
          c.total = (c.pipelines || 0) + (c.shaders || 0) + (c.dstorage || 0) + (c.images || 0);
          push();
        }, 1200);
        break;
      // Move: the picked folder checked (move-refused: not empty), the confirm, the copy's steps, the new folder
      case 'moveCaches':
        state.caches.planning = true; push();
        setTimeout(function () {
          state.caches.planning = false; push();
          var c = state.caches;
          if (hash === 'move-refused') post({ type: 'cacheMove', state: 'refused', words: 'That folder isn’t empty. Choose an empty folder, or make a new one.' });
          else post({ type: 'cacheMove', state: 'confirm', token: 'preview', from: state.paths.cache, to: 'E:\\LarpCache', bytes: c.total || 32.2e9,
                            files: 48213, need: (c.total || 32.2e9) + 0.5e9, free: 1.62e12, after: 1.62e12 - (c.total || 32.2e9), drive: 'E:', fromDrive: 'C:', toDefault: false,
                            unfinished: hash === 'move-unfinished' });
        }, 500);
        break;
      case 'moveCachesCancel': break;
      case 'moveCachesGo':
        if (msg.token !== 'preview') break;
        var of = state.caches.total || 32.2e9, done = 0;
        state.caches.moving = true;
        state.busy = { stage: 'moving', since: new Date().toISOString(), what: 'caches', step: 'copying', done: 0, of: of, to: 'E:\\LarpCache' }; push();
        var copy = moveTimer = setInterval(function () {
          done = Math.min(of, done + of / 8);
          state.busy = { stage: 'moving', since: state.busy.since, what: 'caches', step: done < of ? 'copying' : 'removing', done: done, of: of, to: 'E:\\LarpCache' }; push();
          if (done < of) return;
          clearInterval(copy); moveTimer = 0;
          setTimeout(function () {
            state.busy = null; state.caches.moving = false;
            state.paths = { cache: 'E:\\LarpCache', cacheFree: 1.62e12 - of, cacheCustom: true };
            state.caches.drive = 'E:'; state.caches.driveFree = 1.62e12 - of; state.caches.driveSize = 2e12;
            push();
            post({ type: 'cacheMove', state: 'done', words: 'The caches are in E:\\LarpCache now.', note: '' });
          }, 500);
        }, 400);
        break;
      case 'pickGame':
        state.game = { set: true, version: '1.0.2.1', dir: 'D:\\Games\\SeriesX\\Copy', offered: false }; state.setupError = '';
        push(); break;
      case 'finishSetup': state.firstStart = false; state.shortcut.exists = !!msg.shortcut; push(); break;
      case 'checkPc':
        var was = state.compat;
        state.compat = JSON.parse(JSON.stringify(was)); state.compat.state = 'checking'; push();
        setTimeout(function () { state.compat = was.rows.length ? was : PCS.tested; push(); }, 1800);
        break;
      case 'controlsRead': push(); break;
      case 'catalog': post({ type: 'catalog', entries: [
        { name: 'LARP_FRAME_RATE', reads: 'Value', def: '30', text: 'Frame-rate cap' },
        { name: 'LARP_EARLY_DEPTH', reads: 'Set', def: 'off', text: 'Early depth testing', rebuild: true },
      ] }); break;
      case 'set':
        if (msg.key !== 'lastTab') post({ type: 'settingResult', key: msg.key });
        if (msg.key === 'autoBackups') { state.save.autoBackups = Number(msg.value); push(); break; }
        if (msg.key === 'autoUpdate') { U.auto = !!msg.value; push(); break; }
        // the keyboard and the mouse, as Controls.cs writes them and reads them back
        if (msg.key === 'control') { controlSet(msg.value.name, msg.value.value); push(); break; }
        if (msg.key === 'keysDefault') { CTL.actions.forEach(function (a) { if (a.layout === msg.value) a.keys = a.def.slice(); }); CTL.read++; push(); break; }
        if (msg.key !== 'lastTab') {
          state.settings[msg.key] = msg.value;
          // (as Switches.ExtraFrameRate: the last LARP_FRAME_RATE line of 1 to 60)
          if (msg.key === 'extra') {
            var r = '';
            String(msg.value || '').split('\n').forEach(function (l) { var m = /^\s*LARP_FRAME_RATE\s*=\s*0*([1-9]\d?)\s*$/i.exec(l); if (m && +m[1] <= 60) r = m[1]; });
            state.settings.frameRateExtra = r;
            // (as Switches.ExtraWorkers: the last LARP_PIPELINE_WORKERS line)
            var w = '';
            String(msg.value || '').split('\n').forEach(function (l) { var m = /^\s*LARP_PIPELINE_WORKERS\s*=\s*(.*?)\s*$/i.exec(l); if (m) w = m[1]; });
            state.settings.compileThreadsExtra = w;
          }
          push();
        }
        break;
      // the updater, pretended: a check that finds 0.2.1 and downloads it; Restart and update puts it in place
      case 'updateCheck':
        if (U.stage === 'checking' || U.stage === 'downloading') break;
        U.stage = 'checking'; U.error = ''; push();
        setTimeout(function () {
          U.stage = 'downloading'; U.version = '0.2.1'; U.got = 0; U.of = 15.3e6; push();
          var t = setInterval(function () {
            U.got = Math.min(U.of, U.got + 2.4e6);
            if (U.got >= U.of) { clearInterval(t); U.stage = 'ready'; U.checked = new Date().toISOString(); }
            push();
          }, 250);
        }, 900);
        break;
      case 'updateApply':
        U.applying = true; push();
        setTimeout(function () { U.applying = false; U.updatedFrom = state.version; state.version = U.version; U.stage = 'newest'; U.version = null; push(); }, 1500);
        break;
      case 'playSafe': case 'play': play(); break;
      case 'profile':
        if (!state.profiles) state.profiles = { names: [], preset: 'Custom' };
        if (msg.action === 'save') state.profiles.names.push(msg.name);
        if (msg.action === 'delete') state.profiles.names = state.profiles.names.filter(function (n) { return msg.name !== n; });
        if (msg.action === 'preset') state.profiles.preset = msg.name;
        post({ type: 'settingResult', key: 'profile' });
        push();
        break;
      case 'stopGame':
        state.busy = null;
        state.runningLog = null;
        state.lastSession = { ok: true, how: 'stopped', code: '1', seconds: 2520, log: running || sessions[0].id, at: new Date().toISOString(), stats: stats, cause: null };
        push(); break;
      // importing saves, pretended: a look that finds FOUND, an import of the ones kept on
      case 'importSaves':
        post({ type: 'saveScan', state: 'looking', zip: msg.from === 'zip' });
        setTimeout(function () {
          var f = JSON.parse(JSON.stringify(FOUND));
          f.zip = msg.from === 'zip';
          if (f.zip) f.from = '%USERPROFILE%\\Downloads\\saves.zip';
          post(f);
        }, 700);
        break;
      case 'importSavesGo':
        var chosen = FOUND.saves.filter(function (v) { return (msg.names || []).indexOf(v.name) >= 0; });
        post({ type: 'saveImport', state: 'importing', count: chosen.length });
        setTimeout(function () {
          post({ type: 'saveImport', ok: true, count: chosen.length, replaced: chosen.filter(function (v) { return v.replaces; }).length, backup: BACKUP });
        }, 800);
        break;
      case 'importCancel': break;
      case 'savesList':
        post({ type: 'savesList', state: 'reading' });
        readTimer = setTimeout(function () {
          // (#saves-manage-moving: the caches began to move while the saves were read)
          if (hash === 'saves-manage-moving') {
            state.caches.moving = true;
            state.busy = { stage: 'moving', since: ago(1), what: 'caches', step: 'copying', done: 1.2e9, of: 32.2e9, to: 'E:\\LarpCache' };
            push();
          }
          var empty = hash === 'saves-manage-empty';
          post({ type: 'savesList', ok: true, saves: empty ? [] : MINE, backups: empty ? BACKUPS.slice(0, 1) : BACKUPS });
        }, 300);
        break;
      case 'backupSaves':
        state.save.backingUp = true; push();
        post({ type: 'saveBackup', state: 'saving' });
        backupTimer = setTimeout(function () {
          state.save.backingUp = false; push();
          post({ type: 'saveBackup', ok: true, count: MINE.length, name: 'larpslop-saves-20261207-2215.zip', folder: '%USERPROFILE%\\Documents', bytes: 1893122 });
        }, 700);
        break;
      case 'restoreBackup':
        post({ type: 'saveScan', state: 'looking', zip: false });
        setTimeout(function () {
          var b = BACKUPS.filter(function (x) { return x.id === msg.id; })[0];
          post({ type: 'saveScan', ok: true, kind: 'found', token: 'preview', zip: false, older: 0, looked: 4, cut: false, broken: [],
                 from: '%LOCALAPPDATA%\\larpslop\\save-backups\\' + msg.id, saves: (b ? b.saves : []).map(function (v) {
                   var mine = MINE.filter(function (x) { return x.name === v.name; })[0];
                   return { name: v.name, display: v.display, when: v.when, bytes: v.bytes, encrypted: v.encrypted, replaces: !!mine,
                            yours: mine ? mine.display : null, yoursWhen: mine ? mine.when : null };
                 }) });
        }, 500);
        break;
      // (the clipboard: taken, or held by another program in #log-copy-failed)
      case 'copy':
        if (hash === 'log-copy-failed') post({ type: 'copied', ok: false, error: 'Another program is using the clipboard. Try again.' });
        else post({ type: 'copied', ok: true });
        break;
      case 'export':
        if (hash === 'export-failed') { post({ type: 'exported', ok: false, error: 'Access to the path is denied.', denied: true, gone: false }); break; }
        if (hash === 'export-gone') { post({ type: 'exported', ok: false, gone: true, error: 'That log is gone from the logs folder.' }); break; }
        post({ type: 'exporting' });
        exportTimer = setTimeout(function () { post({ type: 'exported', ok: true, name: 'larpslop-log-20261202-2146.zip', folder: '%USERPROFILE%\\Desktop', bytes: 418304, hidden: msg.hide }); }, 600);
        break;
      default: break;
    }
  });

  function controlSet(name, value) {
    var a = name.indexOf('key_') === 0 ? action(name.slice(4)) : null;
    // (as Controls.cs reads the file: `none` is no key, a list is split at its commas)
    if (a) a.keys = value === 'default' ? a.def.slice() : value === 'none' ? [] : String(value).split(/\s*,\s*/).filter(Boolean);
    else if (name === 'keyboard_layout') CTL.layout = value;
    else if (name === 'mouse_look') CTL.mouseLook = value === 'on';
    else if (name === 'mouse_invert') CTL.invert = value === 'on';
    else if (name === 'raw_mouse') CTL.rawMouse = value === 'on';
    else if (name === 'mouse_sensitivity') CTL.sensitivity = +value;
    else if (name === 'steering_ease') CTL.steeringEase = value;
    else if (name === 'throttle_ease') CTL.throttleEase = value;
    else if (name === 'button_prompts') CTL.prompts = value === 'default' ? 'auto' : value;
    else if (name === 'rt_dynamic_shadows') CTL.movingShadows = value !== 'off';
    else if (name === 'first_person') CTL.firstPerson = value === 'on';
    else if (name === 'vehicle_auto_center') CTL.vehicleCamera = value === 'default' ? 'auto' : value;
    // (the picture settings, read back as Controls.cs does: the value as written, in controls.picture)
    else if (PICTURE.indexOf(name) >= 0) { CTL.picture = Object.assign({}, CTL.picture); CTL.picture[name] = String(value); }
    CTL.read++;
  }

  // A short pretend start, so the bar can be seen moving in a browser: larp.exe starting, its count of pipelines
  // at the game's menu when none are kept (the count climbs fast in the first seconds), the title's input.
  function play() {
    var first = !state.caches.kept, of = 0, made = 0, began = new Date().toISOString();
    state.lastSession = null;
    var b = live(0, first);
    b.stage = 'starting';
    state.busy = b;
    push();
    var ticks = 0;
    var timer = setInterval(function () {
      if (!state.busy || state.busy !== b) return clearInterval(timer);
      ticks++;
      if (first && made < FIRST) {
        of = Math.min(FIRST, of + (ticks < 4 ? 19000 : 0));
        made = Math.min(of, made + (ticks < 4 ? 300 : 4000));
        b.stage = 'compiling';
        b.compile = { made: made, of: of, held: true, began: began, at: new Date().toISOString(), rate: ticks >= 3 ? 89.6 : null };
        push();
        return;
      }
      clearInterval(timer);
      delete b.compile;
      b.stage = 'running';
      b.since = new Date().toISOString();
      state.caches.kept = true;
      push();
    }, 400);
  }
})();
