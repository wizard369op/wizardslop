// LARPSLOP launcher, the window's script. Copyright (C) 2026 the LARPSLOP contributors. GPL-3.0-or-later.
// The host (larpslop.exe) sends its state as raw facts; every word the window shows is written here.
// To the host: chrome.webview.postMessage({cmd, ...}).
// From it: {type: 'state' | 'tab' | 'log' | 'exporting' | 'exported', ...}.
//
// The home screen, Settings, System information and Log share the host's state.
(function () {
  'use strict';

  const $ = (s, r) => (r || document).querySelector(s);
  const $$ = (s, r) => Array.prototype.slice.call((r || document).querySelectorAll(s));
  const webview = window.chrome && window.chrome.webview;
  let preview = null;            // the stand-in host (preview.js), when there is no larpslop.exe
  let S = null;                  // the last state
  const app = $('#app');
  const stage = $('#stage');
  const root = document.documentElement;          // (<html>: the Text size, the keyboard's cue-off)
  const TEXT_SIZES = ['100', '115', '130'];

  function send(cmd, data) {
    const msg = Object.assign({ cmd: cmd }, data || {});
    if (webview) webview.postMessage(msg);
    else if (preview) preview(msg);
  }

  // ================================================================ words: numbers, times, names

  const nf = new Intl.NumberFormat('en-US');
  const n = (x) => (x == null || isNaN(x) ? '' : nf.format(x));
  const esc = (s) => String(s == null ? '' : s).replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' })[c]);
  const SEP = '<span class="sep">·</span>';
  const NB = '\u00a0';                  // (a no-break space: a figure and its unit stay on one line)
  function plural(x, one, many) { return n(x) + ' ' + (x === 1 ? one : many); }
  // a length of time in a few words: 40 s, 12 min, 1 h 5 min
  function mins(s) {
    if (s == null || isNaN(s)) return '';
    s = Math.max(0, Math.round(s));
    if (s < 60) return s + NB + 's';
    const m = Math.round(s / 60);
    return m < 60 ? m + NB + 'min' : Math.floor(m / 60) + NB + 'h' + (m % 60 ? ' ' + (m % 60) + NB + 'min' : '');
  }
  // a running clock: 4:07, 1:02:09
  function clockText(s) {
    s = Math.max(0, Math.floor(s || 0));
    const h = Math.floor(s / 3600), m = Math.floor((s % 3600) / 60), r = s % 60;
    const two = (x) => (x < 10 ? '0' : '') + x;
    return h ? h + ':' + two(m) + ':' + two(r) : m + ':' + two(r);
  }
  // a time of day: 21:04, or 9:04 PM where Windows' own time format has 12 hours (the host's hour12; the page's own
  // locale follows Windows' language, not its regional format)
  function hhmm(iso) {
    const d = new Date(iso);
    if (isNaN(d)) return '';
    return S && S.hour12 ? d.toLocaleTimeString('en-US', { hour: 'numeric', minute: '2-digit' }) : d.toLocaleTimeString('en-GB', { hour: '2-digit', minute: '2-digit' });
  }
  function since(iso) { const t = Date.parse(iso); return isNaN(t) ? 0 : Math.max(0, (Date.now() - t) / 1000); }
  function gbText(gb) { return gb == null ? '' : gb >= 1000 ? (gb / 1000).toFixed(1) + NB + 'TB' : Math.round(gb) + NB + 'GB'; }
  // (binary units, as Explorer shows them; 0 is "0 bytes", never rounded up to 1 KB)
  function sizeText(bytes) {
    if (bytes == null || isNaN(bytes)) return '';
    bytes = Math.max(0, Number(bytes));
    if (bytes < 1024) return bytes + NB + (bytes === 1 ? 'byte' : 'bytes');
    if (bytes < 1048576) return Math.max(1, Math.round(bytes / 1024)) + NB + 'KB';
    if (bytes < 1073741824) return (bytes / 1048576).toFixed(1) + NB + 'MB';
    if (bytes < 1099511627776) return (bytes / 1073741824).toFixed(1) + NB + 'GB';
    return (bytes / 1099511627776).toFixed(2) + NB + 'TB';
  }
  // the names Windows gives, the way people say them
  function cleanName(s) {
    return String(s || '').replace(/\((R|TM|tm|r)\)/g, '').replace(/\s+CPU\b/, '').replace(/\s*@.*$/, '')
      .replace(/\s+\d+-Core Processor/i, '').replace(/\s+with Radeon.*$/i, '').replace(/\s+Processor$/i, '').replace(/\s+/g, ' ').trim();
  }
  function osName(r) {
    const m = /^(Windows (?:10|11))\b/.exec(r.product || '');
    const base = m ? m[1] : r.product || 'Windows';
    return r.displayVersion ? base + ' ' + r.displayVersion : base;
  }
  // System information's Windows row, after its label: the edition, the version and the build (11 Pro 24H2, build
  // 26100.2605)
  function osLine(r) {
    const ed = String(r.product || '').replace(/^Windows\s+/i, '') || 'Windows';
    const build = r.build ? 'build ' + r.build + (r.ubr ? '.' + r.ubr : '') : '';
    return ed + (r.displayVersion ? ' ' + r.displayVersion : '') + (build ? ', ' + build : '');
  }

  // ================================================================ icons (own drawings, 24 grid, stroked)
  //
  // One drawing for each meaning: folder opens a folder; ext a page in the browser; down brings in (Import), up takes
  // out (Export); copy puts on the clipboard, sum a summary on it; refresh checks or measures again; sliders is
  // Settings; cmp sets sessions side by side; pkg is a backup; undo goes back to before; chevD a group that opens.

  const ICON = {
    play: '<path d="M8.2 5.4v13.2a.9.9 0 0 0 1.37.77l10.3-6.6a.9.9 0 0 0 0-1.53L9.57 4.63A.9.9 0 0 0 8.2 5.4z" fill="currentColor" stroke="none"/>',
    folder: '<path d="M3.5 7.2c0-.9.7-1.7 1.6-1.7h4l2.1 2.2h7.7c.9 0 1.6.7 1.6 1.6v7.9c0 .9-.7 1.6-1.6 1.6H5.1c-.9 0-1.6-.7-1.6-1.6z"/>',
    check: '<path d="M5 12.6l4.4 4.4L19 7.4"/>',
    x: '<path d="M6.5 6.5l11 11M17.5 6.5l-11 11"/>',
    chevR: '<path d="M9.5 6.5l5.5 5.5-5.5 5.5"/>',
    chevD: '<path d="M6.5 9.5l5.5 5.5 5.5-5.5"/>',
    sliders: '<path d="M4 7.5h9M17.5 7.5H20M4 16.5h3.5M12 16.5h8"/><circle cx="15.2" cy="7.5" r="2.2"/><circle cx="9.7" cy="16.5" r="2.2"/>',
    log: '<rect x="4.5" y="3.5" width="15" height="17" rx="2"/><path d="M8.5 8.5h7M8.5 12h7M8.5 15.5h4"/>',
    refresh: '<path d="M19.5 12a7.5 7.5 0 1 1-2.2-5.3"/><path d="M19.8 4.6v4.6h-4.6"/>',
    lock: '<rect x="5.5" y="10.5" width="13" height="9.5" rx="2"/><path d="M8.5 10.5V8a3.5 3.5 0 0 1 7 0v2.5"/>',
    disc: '<circle cx="12" cy="12" r="8.5"/><circle cx="12" cy="12" r="2.3"/>',
    monitor: '<rect x="3" y="4" width="18" height="12.5" rx="2"/><path d="M9 20h6M12 16.5V20"/>',
    pad: '<path d="M7.6 7.5h8.8a4.6 4.6 0 0 1 4.5 5.4l-.5 2.7a2.7 2.7 0 0 1-4.7 1.3L14 15h-4l-1.7 1.9a2.7 2.7 0 0 1-4.7-1.3l-.5-2.7a4.6 4.6 0 0 1 4.5-5.4z"/><path d="M8.5 10.3v3M7 11.8h3"/><circle cx="15.6" cy="11.3" r=".6" fill="currentColor"/><circle cx="17" cy="12.8" r=".6" fill="currentColor"/>',
    code: '<path d="M9 7.5L4.5 12 9 16.5M15 7.5l4.5 4.5-4.5 4.5"/>',
    info: '<circle cx="12" cy="12" r="8.5"/><path d="M12 11v5.2"/><path d="M12 7.9v.1" stroke-width="2.4"/>',
    bang: '<path d="M12 6.5v7"/><path d="M12 17.4v.1" stroke-width="2.6"/>',
    spin: '<path d="M12 3.5a8.5 8.5 0 1 1-8.5 8.5"/>',
    stop: '<rect x="7" y="7" width="10" height="10" rx="1.5" fill="currentColor" stroke="none"/>',
    down: '<path d="M12 4.5v10.5M7.5 10.5L12 15l4.5-4.5"/><path d="M5 19.5h14"/>',
    up: '<path d="M12 15V4.5M7.5 9L12 4.5 16.5 9"/><path d="M5 19.5h14"/>',
    ext: '<path d="M7 17l10-10M9.5 7H17v7.5"/>',
    sum: '<rect x="5.5" y="4.5" width="13" height="16" rx="1.8"/><path d="M9 4.5V3.5h6v1M8.8 10h6.4M8.8 13.5h6.4M8.8 17h3.8"/>',
    cmp: '<rect x="3.5" y="5" width="7.5" height="14" rx="1.5"/><rect x="13" y="5" width="7.5" height="14" rx="1.5"/><path d="M5.8 9h3M5.8 12h3M15.3 9h3M15.3 12h3"/>',
    plus: '<path d="M12 6.5v11M6.5 12h11"/>',
    chevU: '<path d="M6.5 14.5l5.5-5.5 5.5 5.5"/>',
    search: '<circle cx="10.5" cy="10.5" r="6"/><path d="M15 15l4.5 4.5"/>',
    copy: '<rect x="8.5" y="8.5" width="11" height="11" rx="2"/><path d="M15.5 8.5V6.2a1.7 1.7 0 0 0-1.7-1.7H6.2a1.7 1.7 0 0 0-1.7 1.7v7.6a1.7 1.7 0 0 0 1.7 1.7h2.3"/>',
    pkg: '<path d="M12 3.6l7.6 4.1v8.6L12 20.4l-7.6-4.1V7.7z"/><path d="M4.6 7.8L12 11.9l7.4-4.1M12 11.9v8.4"/>',
    star: '<path d="M12 3.9l2.63 5.32 5.87.86-4.25 4.14 1 5.85L12 17.3l-5.25 2.77 1-5.85L3.5 10.08l5.87-.86z"/>',
    undo: '<path d="M9 5.5L5 9.5l4 4"/><path d="M5 9.5h9a4.75 4.75 0 0 1 0 9.5h-3"/>',
  };
  function icon(name, cls) {
    return '<svg class="ic ' + (cls || '') + '" viewBox="0 0 24 24" aria-hidden="true" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">' + ICON[name] + '</svg>';
  }
  // the mark: a cream square that drips (build-launcher.ps1 draws the same for the exe's icon)
  const MARK = '<svg viewBox="0 0 32 32" aria-hidden="true">' +
    '<defs><linearGradient id="mk-g" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="#ffc58f"/><stop offset="1" stop-color="#ff5c9a"/></linearGradient>' +
    '<clipPath id="mk-c"><rect x="3" y="3" width="26" height="26" rx="8"/></clipPath></defs>' +
    '<g clip-path="url(#mk-c)"><rect x="0" y="0" width="32" height="12.5" fill="url(#mk-g)"/>' +
    '<rect x="9" y="8" width="5" height="14.5" rx="2.5" fill="url(#mk-g)"/><rect x="19" y="8" width="4.2" height="9" rx="2.1" fill="url(#mk-g)"/></g>' +
    '<rect x="3" y="3" width="26" height="26" rx="8" fill="none" stroke="currentColor" stroke-width="2"/></svg>';

  // a table looked up with words read from a log or the host (its end line's how, code, cause, a reason): no
  // Object.prototype behind it, so "constructor" or "toString" finds nothing
  const table = (o) => Object.assign(Object.create(null), o);

  // ================================================================ the PC check, in words
  //
  // The host's probe (Compat.Judge) sends rows {id, status: tested | ok | unknown | warn | fail, reason, reasons (the
  // worst first), and what it read}. A row that fails is a block: the part, what it lacks and what to do (blocker). A
  // warning is a note (pcNotes): counted on the line under Play, said in full in System information. Nothing here rates
  // the PC: the "ok" reasons, which only said a part wasn't tried, are not shown.
  function rowsOf(c) { const R = {}; ((c && c.rows) || []).forEach((r) => { R[r.id] = r; }); return R; }
  const reasonsOf = (r) => (r.reasons && r.reasons.length ? r.reasons : r.reason ? [r.reason] : []);
  const joinAnd = (a) => (a.length < 2 ? a.join('') : a.slice(0, -1).join(', ') + ' and ' + a[a.length - 1]);
  const ZIP_AGAIN = 'Extract the whole LARPSLOP ZIP again.';
  const DX12U = 'The game needs a DirectX 12 Ultimate card: Radeon RX 6000, GeForce RTX 20, Intel Arc or newer.';
  const FAILS = /^(no-card|no-sm66|no-tier3|no-mesh|no-waveops|no-avx2|ram-tiny|os-32bit|os-old|vcrt-missing|disk-full|larp-missing|files-missing|game-missing|game-version)$/;
  // what a card too old for the game lacks (the barriers too: on such a card they are one more thing it lacks)
  const GPU_LACKS = table({ 'no-sm66': 'Shader Model 6.6', 'no-tier3': 'resource binding tier 3', 'no-mesh': 'mesh shaders',
    'no-waveops': 'wave operations', 'no-barriers': 'enhanced barriers' });
  const failsOf = (s) => ((s.compat || {}).rows || []).filter((r) => r.status === 'fail');
  const MAKER = table({ '0x1002': 'AMD', '0x10de': 'NVIDIA', '0x8086': 'Intel' });
  // A card of the families DX12U names. Each has every feature the check asks for, so what such a card lacks, its driver
  // (or an old Windows) lacks. AMD's by larp's own table of device ids (Switches.AmdGen: RDNA 2, 3 and 4), the others by
  // name.
  function dx12uCard(r) {
    const d = parseInt(r.deviceId, 16), name = String(r.name || '');
    if (r.vendorId === '0x1002') return (d >= 0x73a0 && d <= 0x73ff) || (d >= 0x7420 && d <= 0x749f) || (d >= 0x7500 && d <= 0x75ff);
    if (r.vendorId === '0x10de') return /\bRTX\b/.test(name);
    if (r.vendorId === '0x8086') return /\bArc\b/.test(name);
    return false;
  }

  // A row that fails, in words: {fact, how (what to do, short: the home screen), full (the longer how, for System
  // information), det (more, for System information), act: [data-act, label, icon] (the fix this window can start),
  // still: Check again can't change it (the launcher looks for larp.exe at its start)}
  function blocker(r, s) {
    const rs = reasonsOf(r), name = cleanName(r.name);
    switch (r.id) {
      case 'gpu': {
        const lacks = rs.map((x) => GPU_LACKS[x]).filter(Boolean), failing = rs.filter((x) => FAILS.test(x));
        const update = 'Update the graphics driver from ' + (MAKER[r.vendorId] || 'AMD, NVIDIA or Intel') + ', then check again.';
        const det = lacks.length ? 'It lacks ' + joinAnd(lacks) + '.' : '';
        if (r.reason === 'no-card' || !name) {
          return { fact: 'No graphics card the game can use was found.', how: 'Update Windows and the graphics driver, then check again.',
            full: 'Update Windows and the graphics driver, then check again. ' + DX12U };
        }
        if (dx12uCard(r)) {
          return { fact: 'The driver for your graphics card, ' + name + ', is too old for the game.',
            how: r.oldWindows ? 'Update Windows and the graphics driver, then check again.' : update, det: det };
        }
        // (only the shader model missing: a driver too old for the card, more likely than a card too old)
        if (failing.length === 1 && failing[0] === 'no-sm66') {
          return { fact: 'Your graphics card, ' + name + ', or its driver is too old for the game.', how: update,
            full: update + ' If this stays, the card can’t run the game. ' + DX12U, det: det };
        }
        return { fact: 'Your graphics card, ' + name + ', is too old for the game.', how: 'The game needs a DirectX 12 Ultimate card.',
          full: DX12U + (r.oldWindows ? ' If yours is one of them, update Windows and the graphics driver.' : ''), det: det };
      }
      case 'cpu':
        if ((r.missing || []).indexOf('OS-AVX') >= 0) return { fact: 'Windows has AVX turned off.', how: 'The game’s code uses AVX and AVX2 throughout, so it stops at once.' };
        return { fact: name ? 'Your processor, ' + name + ', lacks AVX2.' : 'This processor lacks AVX2.',
          how: 'The game’s code uses it throughout, so it stops at once.',
          full: 'The game’s code uses it throughout, so it stops at once. Every Intel Core from 4th gen on and every AMD Ryzen has it.' };
      case 'ram': return { fact: 'This PC has ' + gbText(r.gb) + ' of memory.', how: 'The game needs at least 12' + NB + 'GB.' };
      case 'os':
        if (rs.indexOf('os-32bit') >= 0) return { fact: 'This PC runs 32-bit Windows.', how: 'The game needs 64-bit Windows 10, version 1909 or newer.' };
        return { fact: osName(r) + ' is too old for the game.', how: 'The game needs Windows 10, version 1909 or newer. Update Windows, then check again.' };
      case 'vcrt':
        return { fact: 'The Visual C++ runtime is missing.', how: 'Install Microsoft’s Visual C++ Redistributable (x64), then check again.',
          det: (r.missing || []).length ? 'Missing: ' + r.missing.join(', ') + '.' : '', act: ['vcredist', 'Get the runtime', 'ext'] };
      case 'disk':
        return { fact: gbText(r.cacheFreeGb != null ? r.cacheFreeGb : r.freeGb) + ' free on the cache drive.',
          how: 'The first start needs about 12' + NB + 'GB. Free some space, or choose a cache folder on another drive.', act: ['pickCache', 'Change cache folder…', 'folder'] };
      case 'files':
        if (r.reason === 'larp-missing') return { fact: 'larp.exe isn’t next to LARPSLOP.', how: ZIP_AGAIN + ' Then open LARPSLOP again.', still: true };
        return { fact: 'Files are missing next to larp.exe' + ((r.missing || []).length ? ': ' + r.missing.join(', ') : '') + '.', how: ZIP_AGAIN + ' Then check again.' };
      case 'game': {
        const v = (s.game || {}).version;
        if (r.reason === 'game-version') return { fact: 'Your copy of the game' + (v ? ', version ' + v + ',' : '') + ' isn’t the version LARPSLOP runs.',
          how: 'Choose the folder of the version it runs. The README says which version that is.', act: ['pickGame', 'Choose game folder…', 'folder'] };
        return { fact: 'Your copy of the game isn’t in its folder any more.', how: 'Choose its folder again.', act: ['pickGame', 'Choose game folder…', 'folder'] };
      }
      default: return { fact: 'The check found a problem (' + (r.reason || r.id) + ').', how: 'The launcher log in the Log says more.' };
    }
  }

  // The blocks as a list: each its fact, what to do and its fix's button (all but the one Play's slab has become:
  // onSlab). The home screen has each one's short how; full: System information, with the longer how, what a card lacks
  // and the runtime's missing files.
  function blockers(s, onSlab, full) {
    const fails = failsOf(s);
    if (!fails.length) return '';
    return '<ul class="blockers" role="alert">' + fails.map((r) => {
      const b = blocker(r, s), a = b.act;
      return '<li>' + icon('x') + '<p><b>' + esc(b.fact) + '</b> <span class="why">' + esc(full && b.full ? b.full : b.how) + (full && b.det ? ' ' + esc(b.det) : '') + '</span>' +
        (a && a[0] !== onSlab ? ' ' + sbtn(a[1], a[0], { ic: a[2], key: 'fix-' + r.id }) : '') + '</p></li>';
    }).join('') + '</ul>';
  }

  // A warning in words: what it means and what to do, and a button where this window can do it ([data-act, label,
  // more attributes]).
  const TO_TEXTURES = ['goSettings', 'Display settings', ' data-cat="display" data-group="advanced-graphics"'];
  const TO_CACHES = ['goSettings', 'Cache settings', ' data-cat="advanced" data-group="cache-options"'];
  function noteOf(reason, r, s) {
    const them = (a) => (a.length > 1 ? 'them' : 'it');
    switch (reason) {
      case 'no-barriers': return { what: 'Windows’ own DirectX 12 says this card lacks a feature the game needs (enhanced barriers). The newer DirectX 12 that comes with LARPSLOP may still find it. If it doesn’t, the game won’t start.',
        todo: 'Updating the graphics driver may add it.' };
      case 'wave-other': return { what: 'This card runs shaders in groups of a size LARPSLOP has no code for, so a few effects will likely be missing.', todo: 'No setting changes this.' };
      case 'rdna2-hang': return { what: 'Some RX 6000 cards have been reported to hang. LARPSLOP’s fixes for this are on, but not every card is confirmed yet.',
        todo: 'If the game stops with “the card hung”, play once with crash data and export the log.' };
      case 'rdna4-crash': return { what: 'A driver crash before the menu was reported on RX 9000 cards. LARPSLOP has fixes for it that no player has confirmed yet.',
        todo: 'If it still crashes, export the log (Log → Export).' };
      case 'no-rt11': return { what: 'This card lacks DirectX ray tracing tier 1.1, so LARPSLOP turns the game’s ray tracing off.', todo: 'The game runs without it. No setting changes this.' };
      case 'no-v3': {
        const names = (r.missing || []).filter((x) => x !== 'OS-AVX');
        return { what: 'This processor lacks ' + (joinAnd(names) || 'instructions') + ', which the console’s processor has. If the game uses ' + them(names) + ', it stops at once.',
          todo: 'Every Intel Core from 4th gen on and every AMD Ryzen has ' + them(names) + '.' };
      }
      case 'few-threads': return { what: 'This processor has ' + n(r.threads) + ' threads and the game was made for 14, so it may run slower.', todo: 'Close other programs while you play.' };
      case 'vram-mid': case 'vram-low': return { what: 'The graphics card has ' + gbText(r.gb) + ' of video memory. The game may run short of it and stutter.',
        todo: 'If it stutters, lower Texture detail in Settings → Display → Advanced graphics.', act: TO_TEXTURES };
      case 'ram-mid': case 'ram-low': return { what: 'This PC has ' + gbText(r.gb) + ' of memory. The game takes 13.5' + NB + 'GB of it, and LARPSLOP needs more on top.',
        todo: reason === 'ram-low' ? 'Close other programs while you play, browsers above all. It may still stutter or run out of memory.' : 'If it stutters, close other programs while you play.' };
      case 'no-media': return { what: 'The Media Feature Pack is missing. The game plays its videos with it, so it may stop at a video.', todo: 'Add it in Windows Settings → Apps → Optional features.' };
      case 'disk-low': {
        const g = ((s.settings || {}).dstorageGb) || '256';
        return { what: gbText(r.cacheFreeGb != null ? r.cacheFreeGb : r.freeGb) + ' free on the cache drive. The stream cache keeps game data there, up to ' + g + NB + 'GB, and grows as you play.',
          todo: 'Free some space, or lower the stream cache limit in Settings → Advanced → Caches.', act: TO_CACHES };
      }
      case 'pagefile-small': return { what: 'The page file has a size set by hand, and memory and page file together come to ' + gbText(r.commitGb) + '. The game uses a lot of memory, page file included, and stops when it runs out.',
        todo: 'Let Windows manage the page file: search the Start menu for “advanced system settings”, open Performance → Settings → Advanced → Virtual memory → Change, and tick “Automatically manage paging file size for all drives”.' };
      case 'sac-on': return { what: 'Smart App Control is on. It may block larp.exe, which isn’t signed. This hasn’t been tested yet.', todo: 'If Windows blocks larp.exe, this is the likely reason.' };
      default: return null;
    }
  }
  // facts that are no warning, said with the part they belong to
  function infoOf(reason, r) {
    switch (reason) {
      case 'sm-unknown': return 'Its shader model can’t be read here: Windows’ own DirectX 12 knows 6.5 at most. The newer DirectX 12 that comes with LARPSLOP reads it when the game starts.';
      case 'mesh-unknown': return 'Windows 10 before version 2004 can’t tell whether this card has mesh shaders, which the game needs. larp.exe checks when the game starts.';
      case 'barriers-unknown': return 'Whether it has a DirectX 12 feature the game needs (enhanced barriers) can’t be read here: Windows’ own DirectX 12 is older than the one that comes with LARPSLOP. larp.exe checks when the game starts.';
      case 'two-cards': return 'This PC also has ' + joinAnd(r.others || []) + '. The game uses the card shown here. To give larp.exe another, use Windows Settings → System → Display → Graphics.';
      default: return '';
    }
  }
  // the host's warnings as notes, [{row, reason, what, todo, act}], in its order; a warning with no words here is never
  // dropped: it is said with its reason
  const PART = table({ gpu: 'Graphics card', cpu: 'Processor', vram: 'Video memory', ram: 'Memory', os: 'Windows', vcrt: 'Visual C++ runtime',
    disk: 'Cache drive', files: 'LARPSLOP’s files', game: 'Your copy of the game', commit: 'Page file', sac: 'Smart App Control' });
  function pcNotes(s) {
    const out = [];
    ((s.compat || {}).rows || []).forEach((r) => {
      if (r.status !== 'warn' && r.status !== 'fail') return;
      let said = false;
      reasonsOf(r).forEach((x) => {
        if (FAILS.test(x) || (r.status === 'fail' && GPU_LACKS[x])) { said = true; return; }
        const t = noteOf(x, r, s);
        if (t) { out.push(Object.assign({ row: r, reason: x }, t)); said = true; }
      });
      if (r.status === 'warn' && !said) out.push({ row: r, reason: r.reason || '', what: 'The check flagged this' + (r.reason ? ' (' + r.reason + ')' : '') + '.', todo: 'The launcher log in the Log says more.' });
    });
    return out;
  }

  // The quiet line under Play: this LARPSLOP's version and how many notes the check has (or that it is checking). It
  // opens System information, which says each note in full. more: the screen above it says the problems short, so the
  // line says where the rest is.
  function statusLine(s, more) {
    const checking = !s.compat || s.compat.state === 'checking';
    const k = checking ? 0 : pcNotes(s).length;
    const said = checking ? icon('spin', 'spin') + 'Checking this PC' : k ? plural(k, 'note', 'notes') : '';
    return '<button class="status-line" type="button" data-act="drawer" data-drawer="pc" data-key="status-line" aria-controls="d-pc" title="System information (Ctrl+I)">' +
      '<span class="sr">LARPSLOP </span>' + esc(s.version || '') + (said ? SEP + said : '') +
      (more ? SEP + 'More in System information' : '<span class="sr">. System information</span>') + '</button>';
  }

  // ================================================================ sessions, in words

  // the last game session: the one that just ended, else the newest in the list
  function lastGame(s) {
    const x = s.lastSession;
    if (x && /^(closed|stopped|crashed|failed|unknown)$/.test(x.how || '')) return x;
    const list = (s.sessions || []).filter((y) => y.kind === 'game' && y.how !== 'running');
    return list[0] || null;
  }
  const fps = (x) => Math.round(x);

  const CAUSE = table({
    'cpu': 'Your processor lacks instructions the game needs.',
    'vcrt': 'A part the game needs is missing, most likely the Visual C++ runtime.',
    'os': 'Windows or its Visual C++ runtime is too old for the game.',
    'gpu-removed': 'The graphics card stopped responding to the game.',
    'commit': 'Windows ran out of memory.',
    'version': 'Your copy of the game isn’t the version LARPSLOP runs.',
    'files': 'LARPSLOP’s shader files are missing or couldn’t be read.',
    'driver': 'The graphics driver crashed.',
    'title': 'The game crashed.',
    'self': 'LARPSLOP hit an internal error.',
    'panic': 'LARPSLOP hit an internal error.',
    'abort': 'LARPSLOP hit an internal error.',
    'oldgpu': 'The graphics card or its driver lacks a DirectX 12 feature the game needs (enhanced barriers).',
    'nodevice': 'DirectX 12 couldn’t start on the graphics card.',
    'nomesh': 'The graphics card or its driver is too old for the game: it lacks mesh shaders.',
  });
  const REMOVED = table({ '0x887A0006': 'the card hung', '0x887A0007': 'the card was reset', '0x887A0020': 'a driver error', '0x887A0005': 'the card was removed' });
  // Windows' exit codes, 101 for a panic in larp.exe, 3 for its host abort
  const CODES = table({
    '0xC0000005': 'an access violation', '0xC00000FD': 'a stack overflow', '0xC0000409': 'a failed security check', '0x80000003': 'a breakpoint',
    '0xC000001D': 'an illegal instruction', '0xC0000374': 'heap corruption', '0xE06D7363': 'an unhandled C++ exception', '101': 'a panic in larp.exe', '3': 'an abort',
  });
  const codeText = (code) => 'code ' + code + (CODES[code] ? ', ' + CODES[code] : '');
  // the card's memory at its most in a session, and against the budget the system gave the game only as larp's lines
  // said the two at the same moment (cardSamples, cardOverSamples, cardOverMb): the peak and the lowest budget come
  // from different moments, so their difference is no overage; '' when not known
  const memGb = (mb) => (Math.round(mb / 102.4) / 10).toFixed(1) + NB + 'GB';
  const memSize = (mb) => (mb < 1024 ? Math.round(mb) + NB + 'MB' : memGb(mb));
  function cardMemText(st) {
    if (!st || st.cardMbPeak == null) return '';
    const peak = 'Video memory peaked at ' + memGb(st.cardMbPeak);
    if (st.cardSamples > 0) {
      const over = st.cardOverSamples || 0;
      return peak + (over > 0 ? ', over its budget in ' + n(over) + ' of ' + plural(st.cardSamples, 'sample', 'samples') + ', by up to ' + memSize(st.cardOverMb || 0)
                              : ', within its budget in ' + (st.cardSamples === 1 ? 'the one sample' : 'all ' + n(st.cardSamples) + ' samples'));
    }
    return peak + (st.cardBudgetMb != null ? ' (the budget was as low as ' + memGb(st.cardBudgetMb) + ' at some point; whether use went over it wasn’t recorded)' : '');
  }

  // A session that just ended badly (this launcher's run), until Play is pressed again or what stopped it is gone: the
  // files back beside larp.exe (nofiles, after Check again), a backup made or backups off (backup), another cache
  // folder (larptree).
  let endedSeen = '', treeAt = '', treeCache = null;
  function trouble(s) {
    const x = s.lastSession;
    if (!x || !x.at || x.at === endedSeen || s.busy) return null;
    if (!/^(crashed|failed|backup|norelease|nofiles|larptree)$/.test(x.how || '')) return null;
    const cache = (s.paths || {}).cache || '';
    if (x.how === 'larptree' && treeAt !== x.at) { treeAt = x.at; treeCache = cache; }
    const gone = (x.how === 'nofiles' && Array.isArray(s.missing) && !s.missing.length) ||
      (x.how === 'backup' && s.save && !s.save.autoBackupError) || (x.how === 'larptree' && cache !== treeCache);
    if (gone) { endedSeen = x.at; return null; }
    return x;
  }
  // What ended it, for the stage: {fact, how (what to do), clamp (a line of larp's own, cut at three lines), fix: the
  // slab's [data-act, label, icon] (Play can't get past it), help: "What to try" takes the slab (nothing here fixes it
  // and Play would end the same way), more: "What to try" is offered}. Driver codes, stack details and session figures
  // stay in that dialog and the Log.
  function endedSay(x) {
    const host = String(x.text || '');
    switch (x.how) {
      case 'norelease': return { fact: 'larp.exe isn’t next to LARPSLOP.', how: ZIP_AGAIN + ' Then open LARPSLOP again.' };
      case 'nofiles': return { fact: 'Files are missing next to larp.exe' + ((x.missing || []).length ? ': ' + x.missing.join(', ') : '') + '.',
        how: ZIP_AGAIN + ' Then check again.', fix: ['recheck', 'Check again', 'refresh'] };
      case 'larptree': {
        const dir = host.replace(/^.*source folder\s*/, '');
        return { fact: 'The cache or data folder is inside a LARPSLOP source folder' + (dir && dir !== host ? ', ' + dir : '') + '.',
          how: 'Choose a cache folder outside it.', fix: ['pickCache', 'Change cache folder…', 'folder'] };
      }
      case 'backup': {
        // (AutoSaves' own sentence: its reason kept, its pointer to Settings said by the button)
        const why = host.replace(/^\s*Automatic backup failed\.\s*/i, '').replace(/\s*Check Settings\b.*$/, '');
        return { fact: 'The automatic backup of your saves failed, so the game didn’t start.',
          how: (why ? why + ' ' : '') + 'Check Settings → Game → Automatic backups, or turn them off.', fix: ['settingsGame', 'Game settings', 'sliders'], more: true };
      }
      case 'failed': {
        const why = host.replace(/^the game could not be started:\s*/i, '').trim();
        return { fact: 'The game didn’t start.', how: why ? why.charAt(0).toUpperCase() + why.slice(1) + (/[.!?)]$/.test(why) ? '' : '.') : '', clamp: true, more: true };
      }
    }
    const full = crashSession(x.log || '') || x, id = (x.cause || {}).id || '';
    const w = sessionCause(full), step = crashSteps(full)[0];
    const out = { fact: w.say, how: step ? step.t : '', clamp: true, more: true };
    if (id === 'vcrt' || id === 'os') out.fix = ['vcredist', 'Get the runtime', 'ext'];
    else if (id === 'version') out.fix = ['pickGame', 'Choose game folder…', 'folder'];
    else if (/^(cpu|nomesh|oldgpu|nodevice|files)$/.test(id)) out.help = true;
    return out;
  }
  const troubleWords = (x) => endedSay(x).fact;
  // One problem, said the same way on every screen: the x, the fact in bold, then what to do. (cls 'figure is-error': a
  // folder the first start can't use, which leaves the wordmark its size.)
  function problemLine(fact, how, cls, clamp) {
    return '<div class="' + (cls || 'cause') + '" role="alert">' + icon('x') + '<p class="say' + (clamp ? ' clamp' : '') + '"><b>' + esc(fact) + '</b>' +
      (how ? ' <span class="why">' + esc(how) + '</span>' : '') + '</p></div>';
  }

  // ================================================================ the stage

  // A slot's HTML is replaced only when it changed; the focus stays on the same control (by data-key or data-act). A
  // control that is gone hands the focus to another of its row (the one after it, else before), else to the slot's
  // status ([data-hold-focus]: the bar Play becomes), and only then to the slot's first button.
  function patch(el, html, beforeFocus) {
    if (el.__html === html) return false;
    const a = document.activeElement;
    const had = a && a !== document.body && el.contains(a);
    const key = had ? a.getAttribute('data-key') || a.getAttribute('data-act') : null;
    let near = [];
    if (had) {
      const row = a.closest('.srow, .krow');
      if (row && el.contains(row)) {
        const all = $$('[data-key]', row).map((x) => x.getAttribute('data-key')), i = all.indexOf(key);
        near = i < 0 ? all : all.slice(i + 1).concat(all.slice(0, i).reverse());
      }
    }
    el.innerHTML = html;
    el.__html = html;
    if (beforeFocus) beforeFocus();
    if (had) {
      // (of the row's others, one that works now first, else one that says why it doesn't)
      const there = (x) => x && !x.disabled && !x.closest('[hidden]');
      const works = (x) => there(x) && x.getAttribute('aria-disabled') !== 'true';
      const others = near.map((k) => el.querySelector('[data-key="' + k + '"]'));
      let f = key && (el.querySelector('[data-key="' + key + '"]') || el.querySelector('[data-act="' + key + '"]'));
      f = f || others.filter(works)[0] || others.filter(there)[0];
      f = f || el.querySelector('[data-hold-focus]') || el.querySelector('button:not([disabled]), [tabindex="0"]');
      if (f) f.focus({ preventScroll: true });
    }
    return true;
  }

  function effectiveUpscaler(s) {
    const set = s.settings || {}, raw = ((set.pictureExtra || {}).upscaler || '').split('=')[1] || '';
    const pick = ({ 0: 'off', 1: 'dlss', 2: 'fsr', 3: 'xess' })[raw] || raw.toLowerCase();
    return /^(off|dlss|fsr|xess)$/.test(pick) ? pick : ((s.controls || {}).picture || {}).upscaler || 'default';
  }
  const FIRST_START = 'The first start can take several minutes.';

  // the first start's one choice, kept until the folder is accepted
  let wantShortcut = true;
  function shortcutOpt() {
    return '<label class="opt"><button class="tog sm" type="button" role="switch" data-act="shortcut-choice" aria-checked="' + wantShortcut + '"><i></i></button>Add a desktop shortcut</label>';
  }

  function compileNote(b) {
    const c = b.compile;
    if (c && c.letGo > 0) return 'Some graphics may take longer to appear.';
    if (c && c.slow > 0) return 'Still working. Some steps take longer than others.';
    return b.first ? FIRST_START : c ? 'This can take a few minutes.' : '';
  }

  // the slab: Play, or the step that comes first (a fix: cls 'fix'); o: {cls, key, data (more attributes), spin}
  function slab(label, ic, act, why, o) {
    o = o || {};
    const dis = why ? ' aria-disabled="true" aria-describedby="tip-play"' : '';
    const tip = why ? '<span class="tip" role="tooltip" id="tip-play">' + esc(why) + '</span>' : '';
    return '<button class="play' + (o.cls ? ' ' + o.cls : '') + '" type="button" data-act="' + act + '"' + (o.key ? ' data-key="' + o.key + '"' : '') + (o.data || '') + dis + '>' +
      icon(ic, o.spin ? 'spin' : '') + esc(label) + tip + '</button>';
  }
  // the same step as a glass button beside the slab
  function tallBtn(label, ic, act, why, o) {
    o = o || {};
    return '<button class="btn tall' + (o.cls ? ' ' + o.cls : '') + '" type="button" data-act="' + act + '"' + (o.key ? ' data-key="' + o.key + '"' : '') + (o.data || '') +
      (why ? ' aria-disabled="true" title="' + esc(why) + '"' : '') + '>' + (ic ? icon(ic, o.spin ? 'spin' : '') : '') + esc(label) + '</button>';
  }

  // the caches' move (busy stage 'moving': step checking | copying | saving | removing, done and of in bytes), as HTML:
  // the step in a figure of its own (fig), so a status line around it is said once, not at every percent
  function moveStep(b) {
    const pct = b && b.of > 0 ? Math.min(100, Math.floor((100 * (b.done || 0)) / b.of)) : 0;
    switch (b && b.step) {
      case 'copying': return pct + '%';
      case 'saving': return 'saving the new folder';
      case 'removing': return 'deleting the old copy';
      default: return 'checking';
    }
  }
  function moveText() { return 'Moving the caches' + fig('move'); }

  // The figures that change every second or at every step (the game's clock, a percent, the move's step) are drawn
  // empty and filled after each drawing and each second (fillFigs): the HTML around them stays the same, and a
  // screen reader, which they are hidden from, isn't read a status line again each time they change.
  const fig = (kind, cls) => '<span class="fig' + (cls ? ' ' + cls : '') + '" data-fig="' + kind + '" aria-hidden="true"></span>';
  function figText(kind, b) {
    if (!b) return '';
    if (kind === 'run') return clockText(since(b.since));
    if (kind === 'move') return moveStep(b);
    const c = b.compile;
    if (kind === 'compile') return c && c.of ? Math.floor((100 * Math.min(c.made, c.of)) / c.of) + '%' : '';
    return '';
  }
  function fillFigs() {
    const b = S && S.busy;
    $$('[data-fig]').forEach((e) => {
      const t = figText(e.dataset.fig, b), h = t ? SEP + esc(t) : '';
      if (e.__html !== h) { e.innerHTML = h; e.__html = h; }
    });
  }

  // The move's Cancel: only while it checks the folders or copies (once the new folder is being saved, it goes on to
  // its end). Asked once: "Stopping" until the host says how it ended (cacheMove).
  let moveStopAsked = false;
  function moveCancel(b, tall) {
    if (!b || (b.step && b.step !== 'checking' && b.step !== 'copying')) return '';
    return '<button class="btn ' + (tall ? 'tall' : 'sm') + '" type="button" data-act="moveStop" data-key="move-stop"' +
      (moveStopAsked ? ' aria-disabled="true"' : '') + '>' + (moveStopAsked ? 'Stopping' : 'Cancel') + '</button>';
  }

  // One name for each cache, the same on every row, confirm and status line (the host's CacheName says the same).
  const CACHE_NAMES = table({ pipelines: 'pipeline cache', shaders: 'shader cache', dstorage: 'stream cache', images: 'program cache', old: 'old caches' });
  const cacheName = (what) => CACHE_NAMES[what] || 'caches';

  function playWhy(s) {
    if (!s.release) return 'larp.exe is missing';
    if (s.update && s.update.applying) return 'LARPSLOP is updating';
    if (s.busy && s.busy.stage === 'clearing') return 'Clearing the ' + cacheName(s.busy.what);
    if (s.busy && s.busy.stage === 'moving') return 'The caches are being moved';
    if (s.save && s.save.importing) return 'Saves are being imported';
    if (s.save && s.save.backingUp) return 'Saves are being backed up';
    return '';
  }

  // (the stage's status, which keeps the focus when the control that had it goes: Play pressed with the keyboard leaves
  // the focus on the bar, not on Stop, where a second Enter would ask to stop the game)
  const HOLD = ' tabindex="-1" data-hold-focus';
  // Stop, beside the bar and the Playing status. Beside the car in a short window it shows its icon alone, its name in
  // its tooltip and for screen readers (app.css)
  const STOP = '<button class="btn tall stop" type="button" data-act="stopGame">' + icon('stop') + '<span class="lbl">Stop</span><span class="tip" aria-hidden="true">Stop</span></button>';
  // the bar, and Stop (the game runs from Play on)
  function prepActions() {
    const lab = '<span class="what">' + icon('spin', 'spin') + '<span data-m="what"></span></span><span class="num" data-m="num"></span>';
    return '<div class="prep" id="meter" role="progressbar" aria-valuemin="0" aria-valuemax="100"' + HOLD + '><div class="lab">' + lab +
      '</div><div class="sweep"></div><div class="lab ink" aria-hidden="true">' + lab + '</div></div>' + STOP;
  }

  function renderStage(s) {
    const fails = failsOf(s);
    const b = s.busy, st = b && b.stage;
    const g = s.game || {};
    const prep = st === 'starting' || st === 'compiling';
    // (a batch the game compiles while it runs shows on the same bar)
    const bar = prep || (st === 'running' && !!b.compile);
    const t = trouble(s);
    const cant = !t && !st && fails.length > 0;
    const pwhy = playWhy(s);
    const checking = !s.compat || s.compat.state === 'checking';
    // Check again: the slab when it is the step that helps, else a glass button
    const recheck = (onSlab) => (onSlab ? slab : tallBtn)(checking ? 'Checking' : 'Check again', checking ? 'spin' : 'refresh', 'recheck',
      checking ? 'Checking this PC' : '', { key: 'recheck', spin: checking, cls: onSlab ? 'fix' : '' });
    const fixWhy = (act) => (act === 'pickCache' ? cacheWhy(s) : act === 'recheck' && checking ? 'Checking this PC' : '');
    let figure, actions, below = '';

    if (bar) {
      figure = '';
      actions = prepActions();
      below = '<p class="note">' + compileNote(b) + '</p>';
    } else if (st === 'running') {
      figure = '';
      actions = '<div class="play is-on" role="status"' + HOLD + '><span class="live-dot" aria-hidden="true"></span>Playing' + fig('run', 'clock') +
        '</div>' + STOP;
      below = b.safe ? '<p class="note">Safe start</p>' : '';
    } else if (t) {
      // The fact and what to do; the slab is the step that helps: the fix where this window has one, "What to try"
      // where nothing here fixes it, else Play. "What to try" (its steps, the details, Copy summary and Export log)
      // sits beside it.
      const w = endedSay(t);
      figure = problemLine(w.fact, w.how, '', w.clamp);
      const idData = ' data-id="' + esc(t.log || '') + '"';
      const what = (onSlab) => (onSlab ? slab : tallBtn)('What to try', 'info', 'crashDetails', '', { key: 'crash-details', data: idData, cls: onSlab ? 'fix' : '' });
      const playGlass = tallBtn('Play', 'play', 'play', pwhy);
      if (t.how === 'norelease') actions = slab('Play', 'play', 'play', pwhy);
      else if (w.fix && w.fix[0] === 'recheck') actions = recheck(true) + playGlass;
      else if (w.fix) actions = slab(w.fix[1], w.fix[2], w.fix[0], fixWhy(w.fix[0]), { cls: 'fix', key: 'fix' }) + playGlass + (w.more ? what(false) : '');
      else if (w.help) actions = what(true) + playGlass;
      else actions = slab('Play', 'play', 'play', pwhy) + (w.more ? what(false) : '');
      below = statusLine(s);
    } else if (cant) {
      // Each part that stops the game, with what to do. Every one with a fix here: the first fix takes the slab, as
      // Check again does nothing until it is done. Try anyway stays for a PC the check may have misread.
      const bs = fails.map((r) => blocker(r, s));
      const lead = bs.every((x) => x.act) ? bs[0].act : null;
      figure = blockers(s, lead ? lead[0] : '');
      actions = (lead ? slab(lead[1], lead[2], lead[0], fixWhy(lead[0]), { cls: 'fix', key: 'fix' }) : '') +
        (bs.every((x) => x.still) ? '' : recheck(false)) +
        (s.release ? tallBtn('Try anyway', '', 'play', pwhy, { key: 'try-anyway' }) : '');
      below = (s.firstStart ? shortcutOpt() : '') + statusLine(s, true);
    } else if (s.firstStart && !g.set) {
      figure = s.setupError ? setupLine(s.setupError)
        : '<p class="figure">Choose the folder that holds your own Xbox Series X copy of the game. LARPSLOP also looks in the folders inside it, two levels deep.</p>';
      actions = slab('Choose game folder…', 'folder', 'pickGame', '');
      below = shortcutOpt() + statusLine(s);
    } else {
      if (!s.release) figure = problemLine('larp.exe isn’t next to LARPSLOP.', ZIP_AGAIN + ' Then open LARPSLOP again.', 'figure is-error');
      else if (s.firstStart && s.setupError) figure = setupLine(s.setupError);
      // (where the copy is, under its version: the one Play will run, kept or swapped for another)
      else if (s.firstStart) figure = '<p class="figure">Found your copy' + (g.version ? ', version <span class="n">' + esc(g.version) + '</span>' : '') + '.' +
        (g.dir ? pathHTML(g.dir) : '') + '</p>';
      else figure = '';
      if (st === 'clearing') actions = '<div class="play is-on" role="status"' + HOLD + '>' + icon('spin', 'spin') + 'Clearing the ' + esc(cacheName(b.what)) + '</div>';
      else if (st === 'moving') actions = '<div class="play is-on" role="status"' + HOLD + '>' + icon('spin', 'spin') + moveText(b) + '</div>' + moveCancel(b, true);
      else actions = slab('Play', 'play', 'play', pwhy);
      // (the game an earlier launcher ran, offered: another can be chosen before it is kept)
      if (s.firstStart && g.offered && st !== 'clearing' && st !== 'moving') actions += tallBtn('Choose another folder…', '', 'pickGame', '', { key: 'pick-another' });
      if (s.firstStart) below = shortcutOpt();
      else if (!st && s.release && !(s.caches || {}).kept) below = '<p class="note">' + FIRST_START + '</p>';
      if (!st) below += statusLine(s);
    }

    stage.dataset.mode = st === 'running' ? 'running' : prep ? 'preparing' : t ? 'ended' : cant ? 'cant' : s.firstStart ? 'first' : 'home';
    if (patch($('#s-figure'), figure)) fitPaths($('#s-figure'));
    patch($('#s-actions'), actions);
    patch($('#s-below'), below);
    if (bar) meter(b);
    fillFigs();
    // (what the stage now does, said once when it changes: with a drawer open its header's status says it, and the
    // focus on the bar or the status reads it out itself)
    const said = st === 'starting' ? 'Starting the game' : bar ? 'Preparing graphics' : st === 'running' ? 'Playing' : '';
    if (said !== stageSaid) {
      stageSaid = said;
      const a = document.activeElement;
      if (said && !openId && !(a && $('#s-actions').contains(a))) say(said);
    }
  }
  let stageSaid = '';

  // the host's words for a folder with no game in it, said shorter
  function setupWords(e) {
    if (/executable is not in that folder/i.test(e)) return 'The game isn’t in that folder or the folders inside it. Choose another.';
    return e;
  }
  function setupLine(e) {
    return /executable is not in that folder/i.test(e) ? problemLine('The game isn’t in that folder or the folders inside it.', 'Choose another.', 'figure is-error')
      : problemLine(e, '', 'figure is-error');
  }

  // ---------------------------------------------------------------- updates (the host's Update.cs)
  //
  // state.update: {auto, cant: null | 'source' | 'renamed' | 'readonly' | 'selftest', stage: 'idle' | 'checking' | 'newest' |
  // 'downloading' | 'ready' | 'available' | 'error', checking, applying, version (the newer one), got, of, checked,
  // error, unsigned (a newer one without its signature), updatedFrom (this start put this version in place)}.
  // The pill left of the bar's tools: an update downloaded and checked (its dialog puts it in now), one out that is
  // not installed here (its page), or the version just put in place (its notes).

  let updatedSeen = false;           // "Updated to" clicked: gone until the next start
  const gameOn = (s) => !!(s.busy && /^(starting|compiling|running)$/.test(s.busy.stage || ''));

  function updPill(s) {
    const u = s.update || {};
    const V = (v) => '<span class="v">' + esc(v) + '</span>';
    if (u.applying) return '<span class="upd is-busy" role="status">' + icon('spin', 'spin') + 'Updating</span>';
    if (u.stage === 'ready') {
      // (while it can't go in, the pill says when it will, not only a dimmer dot)
      const job = !gameOn(s) && s.busy && (s.busy.stage === 'clearing' || s.busy.stage === 'moving');
      if (gameOn(s) || job) {
        return '<span class="upd is-wait" role="status"><span class="dot" aria-hidden="true"></span><span class="t">Update' + NB + V(u.version) + ' ' +
          (job ? 'after the current job' : 'after the game closes') + '</span></span>';
      }
      return '<button class="upd" type="button" data-act="update" data-key="upd"><span class="dot" aria-hidden="true"></span>Update ready' + V(u.version) + '</button>';
    }
    if (u.stage === 'available') {
      return '<button class="upd" type="button" data-act="updPage" data-key="upd"><span class="dot" aria-hidden="true"></span><span class="t">LARPSLOP ' + V(u.version) + ' is available</span>' + icon('ext') + '</button>';
    }
    if (u.updatedFrom && !updatedSeen) {
      return '<button class="upd" type="button" data-act="updNotes" data-key="upd">' + icon('check') + 'Updated to' + V(s.version) + SEP + 'What’s new' + icon('ext') + '</button>';
    }
    return '';
  }
  // A click on the pill in its first 600 ms is not taken: it came up under a pointer or a key that was meant for
  // something else (the window opening by itself after an update, a download finishing mid-click).
  let updKind = '', updAt = 0;
  const updFresh = (el) => !!el.closest('#upd') && performance.now() - updAt < 600;
  function renderUpdate(s) {
    const h = updPill(s), k = (/data-act="(\w+)"/.exec(h) || [])[1] || '';
    if (k !== updKind) { updKind = k; updAt = performance.now(); }
    patch($('#upd'), h);
  }

  // "Restart and update": the host puts the downloaded version in place and starts it again
  // A release's notes (Markdown, as the releases page has them) as HTML that is safe to show: every character escaped
  // first, then headings, lists, quotes, code blocks, **bold**, `code` and paragraphs; a link or a picture becomes its
  // words (nothing here leaves the launcher or loads anything).
  function notesHTML(md) {
    const inline = (t) => esc(t)
      .replace(/!?\[([^\]]*)\]\([^)]*\)/g, '$1')
      .replace(/`([^`]+)`/g, '<code>$1</code>')
      .replace(/\*\*([^*]+)\*\*/g, '<b>$1</b>')
      .replace(/(^|[\s(])_([^_]+)_(?=[\s).,;:!?]|$)/g, '$1<i>$2</i>');
    const out = [];
    let para = [], list = null, code = null;
    const flush = () => {
      if (para.length) { out.push('<p>' + inline(para.join(' ')) + '</p>'); para = []; }
      if (list) { out.push('<' + list.tag + '>' + list.items.map((x) => '<li>' + inline(x) + '</li>').join('') + '</' + list.tag + '>'); list = null; }
    };
    String(md || '').replace(/\r\n?/g, '\n').split('\n').forEach((line) => {
      if (code) {
        if (/^\s*```/.test(line)) { out.push('<pre>' + esc(code.join('\n')) + '</pre>'); code = null; } else code.push(line);
        return;
      }
      if (/^\s*```/.test(line)) { flush(); code = []; return; }
      let m;
      if (!line.trim()) { flush(); return; }
      // (a heading's closing #s are cut in code: a pattern for them backtracks without end on a long run of spaces)
      if ((m = /^\s{0,3}(#{1,6})\s+(.*)$/.exec(line))) {
        let t = m[2].trimEnd(), e = t.length;
        while (e > 0 && t.charAt(e - 1) === '#') e--;
        t = t.slice(0, e).trimEnd();
        flush(); out.push('<h5 class="nh' + Math.min(3, m[1].length) + '">' + inline(t) + '</h5>'); return;
      }
      if (/^\s{0,3}([-*_])(\s*\1){2,}\s*$/.test(line)) { flush(); out.push('<hr>'); return; }
      if ((m = /^\s*([-*+]|\d+[.)])\s+(.*)$/.exec(line))) {
        const tag = /\d/.test(m[1]) ? 'ol' : 'ul';
        if (para.length || (list && list.tag !== tag)) flush();
        if (!list) list = { tag: tag, items: [] };
        list.items.push(m[2]);
        return;
      }
      if (list && /^\s{2,}\S/.test(line)) { list.items[list.items.length - 1] += ' ' + line.trim(); return; }
      if (list) flush();
      para.push(line.replace(/^\s*>\s?/, '').trim());
    });
    if (code) out.push('<pre>' + esc(code.join('\n')) + '</pre>');
    flush();
    return out.join('');
  }
  const notesBox = (md, label) => '<div class="notes" role="document" aria-label="' + esc(label) + '">' + notesHTML(md) + '</div>';

  // "What's new": this version's notes, kept from the last look at the releases; without them, its page
  function whatsNew() {
    const u = (S && S.update) || {};
    if (!u.currentNotes) { send('open', { what: 'notes' }); return; }
    dialog({
      title: 'What’s new in LARPSLOP ' + ((S && S.version) || ''), body: notesBox(u.currentNotes, 'Release notes') +
        '<button class="btn sm quiet dlg-link" type="button" data-act="updNotesPage">Open the release page' + icon('ext') + '</button>',
      yes: 'Close', wide: true,
    });
  }

  function updateDialog() {
    const u = (S && S.update) || {};
    if (u.stage !== 'ready' || u.applying || gameOn(S)) return;
    dialog({
      title: 'Update to LARPSLOP ' + u.version + '?',
      lead: 'LARPSLOP closes, installs the update and opens again. This takes a few seconds. Your saves, settings and caches stay as they are.',
      wide: !!u.notes,
      body: (u.notes ? notesBox(u.notes, 'What’s new in ' + u.version) : '') +
        '<p class="dlg-note">After an update, the first game start may take longer while shaders compile.</p>' +
        '<p class="dlg-note">' + (u.auto ? 'If you choose Not now, it installs the next time LARPSLOP opens.' : 'If you choose Not now, you can install it later in Settings → About.') + '</p>' +
        '<button class="btn sm quiet dlg-link" type="button" data-act="updPage">What’s new in ' + esc(u.version) + icon('ext') + '</button>',
      yes: 'Restart and update', no: 'Not now', onYes: () => send('updateApply'),
    });
  }

  // ---------------------------------------------------------------- the bar the Play slab becomes

  function soFar(iso) { const t = since(iso); return (t < 60 ? Math.round(t) + NB + 's' : Math.floor(t / 60) + NB + 'min') + ' so far'; }

  function meterWords(b) {
    const c = b.compile;
    // (nothing measured yet: the band that goes along the bar, no value; a full bar read as done)
    if (!c) return { what: 'Starting the game', pct: '', time: '', frac: null };
    // The compile rate varies, so only show elapsed time and progress.
    const pct = c.of ? Math.floor((Math.min(c.made, c.of) / c.of) * 100) + '%' : '';
    return { what: 'Preparing graphics', pct: pct, time: soFar(c.began), frac: c.of ? Math.min(1, c.made / c.of) : null };
  }

  function meter(b) {
    const m = $('#meter');
    if (!m) return;
    const P = meterWords(b);
    // (the time so far after the percent in a box of its own: a bar with no room for both, beside the car in a short
    // window, shows the percent alone, app.css)
    const num = P.pct ? esc(P.pct) + '<span class="so-far"> · ' + esc(P.time) + '</span>' : esc(P.time || '');
    $$('[data-m="what"]', m).forEach((e) => { e.textContent = P.what; });
    $$('[data-m="num"]', m).forEach((e) => { if (e.__html !== num) { e.innerHTML = num; e.__html = num; } });
    const pct = P.frac == null ? 0 : Math.round(P.frac * 1000) / 10;
    $('.ink', m).style.clipPath = 'inset(0 ' + (100 - pct) + '% 0 0)';
    m.classList.toggle('is-busy', P.frac == null);
    m.setAttribute('aria-label', P.what);
    if (P.frac == null) m.removeAttribute('aria-valuenow'); else m.setAttribute('aria-valuenow', String(Math.round(pct)));
    // (the percent only: the time so far, which changes every second, stays on the screen)
    const vt = P.pct ? P.what + ', ' + P.pct : P.what;
    if (m.getAttribute('aria-valuetext') !== vt) m.setAttribute('aria-valuetext', vt);
  }

  // clocks that move while the game runs or the bar works
  let ticker = 0;
  function tick() {
    const st = S && S.busy && S.busy.stage;
    const live = st === 'running' || st === 'compiling';
    if (live && !ticker) ticker = setInterval(() => {
      const b = S && S.busy;
      if (!b) return;
      fillFigs();
      if (b.compile) meter(b);
      busyLine(S);
    }, 1000);
    if (!live && ticker) { clearInterval(ticker); ticker = 0; }
  }

  // ================================================================ drawers
  //
  // LarpSlop.drawer(id, spec) registers one. spec:
  //   title       the header's words
  //   width       'log' (as wide as the window allows) | nothing (560 px, times the Text size)
  //   tools       true: the header gets a .dh-tools slot left of its close button, for the drawer's render to fill
  //   render(body, S)    called when it opens and on every state while open; `body` is the drawer's .dbody (a flex
  //                      column: put a .db for a scrolling body and a .df for a footer, or a layout of its own).
  //                      LarpSlop.ui.patch(el, html) replaces an element's HTML only when it changed, focus kept.
  //   open(opts, S)      before the first render; opts from openDrawer(id, opts) (the Log: {id} of a log to show)
  //   close()            after it closed
  //   state(S)           on every state, open or not
  //   message(m, S)      the host's other messages ('log', 'exporting', 'exported'); true when handled
  //   keydown(e)         a key while it is open; true when handled (Esc then does not close it)
  const DRAWERS = {};
  let openId = null, opener = null;

  function drawer(id, spec) {
    let el = document.getElementById('d-' + id);
    if (!el) {
      el = document.createElement('aside');
      el.id = 'd-' + id;
      el.setAttribute('role', 'dialog');
      el.setAttribute('aria-modal', 'true');
      el.setAttribute('aria-labelledby', 'd-' + id + '-h');
      el.inert = true;
      app.appendChild(el);
    }
    el.tabIndex = -1;          // (a drawer that opens by itself takes the focus as a whole: no ring on its close button)
    el.className = 'drawer' + (spec.width ? ' w-' + spec.width : '') + (openId === id ? ' is-open' : '');
    el.innerHTML = '<header class="dh"><h2 id="d-' + id + '-h">' + esc(spec.title) + '</h2><span class="dh-busy" role="status" hidden></span>' +
      (spec.tools ? '<span class="dh-tools"></span>' : '') + '<button class="ib" type="button" data-act="close" aria-label="Close">' +
      icon('x') + '</button></header><div class="dbody"></div>';
    spec.el = el;
    spec.body = $('.dbody', el);
    DRAWERS[id] = spec;
    if (openId === id && S && spec.render) spec.render(spec.body, S);
    return spec;
  }

  // System information opened over Settings or the Log: {id, key, opener}, that drawer opened again when it closes, the
  // focus back on the control that opened it (Settings, Advanced, View)
  let under = null;
  // `quiet`: opened by itself (the last tab at a start, the host's "tab"), not by the player: the panel takes the focus.
  // focusKey: the control (data-key) to take the focus instead of the close button.
  function openDrawer(id, opts, quiet, focusKey) {
    const spec = DRAWERS[id];
    if (!spec) return;
    const was = openId;
    if (openId && openId !== id) {
      const a = document.activeElement, inside = a && DRAWERS[was].el.contains(a);
      under = id === 'pc' && (was === 'settings' || was === 'log')
        ? { id: was, key: inside ? a.getAttribute('data-key') || '' : '', opener: opener } : null;
      closeDrawer(true);
    } else if (!openId) under = null;
    if (openId !== id) {
      const a = document.activeElement;
      opener = a && a !== document.body ? a : null;
    }
    openId = id;
    app.dataset.drawer = id;
    app.dataset.screen = id;
    spec.el.inert = false;
    spec.el.classList.add('is-open');
    stage.inert = true;
    $$('.tools .ib').forEach((b) => b.setAttribute('aria-expanded', String(b.dataset.drawer === id)));
    if (spec.open) spec.open(opts || {}, S);
    if (S && spec.render) spec.render(spec.body, S);
    busyLine(S);
    // the drawer to reopen at the next start: Settings or the Log; any other (straight from one of them) is none
    // (System information over one of them: that one comes back, and stays the one to reopen)
    if (id === 'settings' || id === 'log') send('set', { key: 'lastTab', value: id });
    else if ((was === 'settings' || was === 'log') && !under) send('set', { key: 'lastTab', value: 'play' });
    setTimeout(() => {
      if (openId !== id) return;
      const f = quiet ? spec.el : (focusKey && $('[data-key="' + focusKey + '"]', spec.el)) || $('[data-autofocus]', spec.el) || $('.dh [data-act="close"]', spec.el);
      if (f) f.focus({ preventScroll: true });
    }, 60);
  }

  function closeDrawer(swap) {
    const spec = DRAWERS[openId];
    if (!spec) return;
    const was = openId;
    spec.el.classList.remove('is-open');
    spec.el.inert = true;
    openId = null;
    delete app.dataset.drawer;
    app.dataset.screen = 'home';
    stage.inert = false;
    $$('.tools .ib').forEach((b) => b.setAttribute('aria-expanded', 'false'));
    if (spec.close) spec.close();
    if (swap) return;
    if (was === 'pc' && under) {
      const u = under;
      under = null;
      openDrawer(u.id, null, false, u.key);
      opener = u.opener;
      return;
    }
    if (was === 'settings' || was === 'log') send('set', { key: 'lastTab', value: 'play' });
    // (back to what opened it; that gone or shut away, as a control in the drawer this one was opened from: the bar's
    // button of that drawer, else the stage's own first control, so the focus never drops to the page)
    const from = opener && opener.closest && opener.closest('.drawer');
    let back = opener && document.contains(opener) && !opener.closest('[inert]') ? opener : null;
    if (!back && from) back = $('.tools [data-drawer="' + from.id.slice(2) + '"]');
    if (!back || !document.contains(back) || back.closest('[inert]')) back = stageFocus();
    if (back) back.focus({ preventScroll: true });
    opener = null;
  }
  // the stage's control to start from: Play (or what stands in its place), its status, else its first button
  function stageFocus() {
    return $('#s-actions .play[data-act]') || $('#s-actions [data-hold-focus]') || $('#stage button:not([disabled])') || $('.tools .ib');
  }

  function renderDrawers(s) {
    Object.keys(DRAWERS).forEach((id) => { const d = DRAWERS[id]; if (d.state) d.state(s); });
    if (openId && DRAWERS[openId].render && s) DRAWERS[openId].render(DRAWERS[openId].body, s);
    busyLine(s);
  }

  // A drawer covers the stage: its header says what Play is doing meanwhile.
  function busyLine(s) {
    if (!openId || !s) return;
    const el = $('.dh-busy', DRAWERS[openId].el);
    const b = s.busy, st = b && b.stage;
    let h = '';
    // (said when it changes; the clock and the percent are figures hidden from it: fillFigs)
    if (st === 'running') h = '<span class="live-dot" aria-hidden="true"></span>Playing' + fig('run');
    else if (st === 'compiling') h = icon('spin', 'spin') + 'Preparing graphics' + fig('compile');
    else if (st === 'starting') h = icon('spin', 'spin') + 'Starting the game';
    else if (st === 'clearing') h = icon('spin', 'spin') + 'Clearing the ' + esc(cacheName(b.what));
    else if (st === 'moving') h = icon('spin', 'spin') + moveText(b);
    if (el.__html !== h) { el.innerHTML = h; el.__html = h; }
    el.hidden = !h;
    fillFigs();
  }

  // System information: what stops the game, each with what to do; the notes, each its part, what it means and what to
  // do; then what the check read, and the LARPSLOP and copy of the game Play runs. Nothing is rated. A value the check
  // couldn't read says so. Opened from the line under Play, Settings, Advanced, or Ctrl+I.
  drawer('pc', {
    title: 'System information',
    tools: true,
    render: function (body, s) {
      const checking = !s.compat || s.compat.state === 'checking';
      const r = rowsOf(s.compat), none = !((s.compat || {}).rows || []).length;
      patch($('.dh-tools', DRAWERS.pc.el), sbtn(checking ? 'Checking' : 'Check again', 'recheck',
        { ic: checking ? 'spin' : 'refresh', spin: checking, why: checking ? 'Checking this PC.' : '' }));
      // a fact: its value, "Reading" while the first check runs, else "Couldn't be read"; sub: lines under it
      const fact = (label, v, sub) => '<div><dt>' + label + '</dt><dd>' +
        (v ? v : '<span class="unk">' + (checking && none ? 'Reading' : 'Couldn’t be read') + '</span>') +
        (sub || []).filter(Boolean).map((x) => '<small>' + esc(x) + '</small>').join('') + '</dd></div>';
      const gpu = r.gpu || {}, cpu = r.cpu || {}, os = r.os || {}, disk = r.disk || {};
      const infos = reasonsOf(gpu).map((x) => infoOf(x, gpu));
      let facts = fact('Graphics card', gpu.name && esc(cleanName(gpu.name)), infos) + fact('Driver', gpu.driver && esc(gpu.driver)) +
        fact('Video memory', r.vram && r.vram.gb != null && gbText(r.vram.gb)) +
        fact('Processor', cpu.name && esc(cleanName(cpu.name)) + (cpu.threads ? SEP + plural(cpu.threads, 'thread', 'threads') : '')) +
        fact('Memory (RAM)', r.ram && r.ram.gb != null && gbText(r.ram.gb)) + fact('Windows', os.product && esc(osLine(os))) +
        fact('Cache drive', disk.cacheFreeGb != null ? gbText(disk.cacheFreeGb) + ' free' : '');
      if (r.vcrt) facts += fact('Visual C++ runtime', r.vcrt.status === 'fail' ? 'Missing' : r.vcrt.status === 'unknown' ? '' : 'Installed');
      if (r.commit) facts += fact('Page file', 'Size set by hand' + (r.commit.commitGb != null ? SEP + gbText(r.commit.commitGb) + ' with memory' : ''));
      if (r.sac) facts += fact('Smart App Control', 'On');
      // (which LARPSLOP, and which copy Play starts: what a report asks for first)
      const g = s.game || {}, set = s.settings || {};
      const extra = (set.extra || '').split(/\r?\n/).filter((x) => x.trim() && !x.trim().startsWith('#')).length;
      let ours = fact('Version', esc(s.version || '')) +
        fact('Game folder', g.set && g.dir ? pathHTML(g.dir) : '<span class="unk">Not chosen yet</span>') +
        (g.set ? fact('Game version', g.version && esc(g.version)) : '');
      if (set.dred) ours += fact('Crash data', 'On');
      if (extra) ours += fact('Extra switches', plural(extra, 'switch', 'switches'));
      const notes = checking && none ? [] : pcNotes(s);
      const noteHTML = notes.length ? '<h4 class="sgrp">' + plural(notes.length, 'note', 'notes') + '</h4><ul class="pc-notes">' + notes.map((x) =>
        '<li><b>' + esc(PART[x.row.id] || x.row.id) + '</b><p>' + esc(x.what) + '</p>' + (x.todo ? '<p class="todo">' + esc(x.todo) + '</p>' : '') +
        (x.act ? sbtn(x.act[1], x.act[0], { data: x.act[2] || '', key: 'note-' + x.reason }) : '') + '</li>').join('') + '</ul>' : '';
      if (patch(body, '<div class="db">' + (checking && none ? '' : blockers(s, '', true)) + noteHTML +
        '<h4 class="sgrp">This PC</h4><dl class="specs">' + facts + '</dl><h4 class="sgrp">LARPSLOP</h4><dl class="specs">' + ours + '</dl></div>')) fitPaths(body);
    },
  });

  // ---------------------------------------------------------------- shared by Settings and the Log

  // what an input or a field leaving focus does (data-in="<name>"), and a segmented control that is not a setting
  // (data-seg="<name>" on the group)
  const INPUTS = {}, BLURS = {}, SEGS = {};

  // long paths: cut in the middle to fit their line, the whole path on hover and for screen readers
  const measure = document.createElement('canvas').getContext('2d');
  function pathHTML(p) {
    return '<span class="path" data-path="' + esc(p) + '" title="' + esc(p) + '"><span aria-hidden="true">' + esc(p) + '</span><span class="sr">' + esc(p) + '</span></span>';
  }
  function fitPath(el) {
    const full = el.dataset.path || '', shown = el.firstChild;
    if (!shown) return;
    shown.textContent = full;
    const w = el.clientWidth;
    if (!w || el.scrollWidth <= w + 1) return;
    const cs = getComputedStyle(el);
    measure.font = cs.fontWeight + ' ' + cs.fontSize + ' ' + cs.fontFamily;
    let lo = 4, hi = full.length, best = '…';
    while (lo <= hi) {
      const mid = (lo + hi) >> 1, head = Math.ceil(mid * 0.45);
      const t = full.slice(0, head) + '…' + full.slice(full.length - (mid - head));
      if (measure.measureText(t).width <= w) { best = t; lo = mid + 1; } else hi = mid - 1;
    }
    shown.textContent = best;
  }
  const fitPaths = (root) => $$('.path[data-path]', root).forEach(fitPath);

  function dayText(iso) {
    const d = new Date(iso);
    if (isNaN(d)) return '';
    const today = new Date(); today.setHours(0, 0, 0, 0);
    const that = new Date(d); that.setHours(0, 0, 0, 0);
    const diff = Math.round((today - that) / 864e5);
    // (the year only when it isn't this one)
    return diff === 0 ? 'Today' : diff === 1 ? 'Yesterday' : d.toLocaleDateString('en-GB', d.getFullYear() === today.getFullYear()
      ? { day: 'numeric', month: 'short' } : { day: 'numeric', month: 'short', year: 'numeric' });
  }
  const whenText = (iso) => dayText(iso) + ', ' + hhmm(iso);
  // a time today as 21:04, an older one with its day
  const atText = (iso) => (dayText(iso) === 'Today' ? hhmm(iso) : whenText(iso));
  // the same inside a sentence: "checked yesterday, 21:08"
  const inLine = (t) => t.replace(/^(Today|Yesterday)\b/, (w) => w.toLowerCase());

  // ---------------------------------------------------------------- Settings

  const CATS = [['game', 'Game'], ['display', 'Display'], ['controls', 'Controls'],
                ['advanced', 'Advanced'], ['about', 'About']];
  let cat = 'game';

  // A setting goes to the host as set{key, value}; the line at the foot of the pane says it was kept.
  let savedTimer = 0;
  function setting(key, value) {
    send('set', { key: key, value: value });
  }
  function settingResult(m) {
    if (m.error) {
      const pane = $('#d-settings .spane-in');
      if (pane) {
        pane.__html = null;
        if (openId === 'settings' && S) renderSettings(DRAWERS.settings.body, S);
      }
      dialog({ title: m.key === 'shortcut' ? 'Desktop shortcut not changed' : 'Change not saved', lead: m.error, yes: 'OK' });
    }
    const line = $('#d-settings .saved');
    if (!line) return;
    if (m.error) { clearTimeout(savedTimer); line.classList.remove('is-on'); line.innerHTML = ''; return; }
    const running = !!(S && S.busy && /^(starting|compiling|running)$/.test(S.busy.stage || ''));
    showSaved(m.message || (running ? 'Saved for the next start' : 'Saved'));
  }
  // The line in Settings' header, beside the search: what was kept, for 4 s; faded out, it is emptied, so a screen
  // reader finds no stale "Saved" in it.
  function showSaved(t) {
    const line = $('#d-settings .saved');
    if (!line) return;
    line.innerHTML = icon('check') + esc(t);
    line.classList.add('is-on');
    clearTimeout(savedTimer);
    savedTimer = setTimeout(() => {
      line.classList.remove('is-on');
      savedTimer = setTimeout(() => { line.innerHTML = ''; }, 320);
    }, 4000);
  }

  // a row: its name and a short note on the left, the value and the control on the right
  function srow(name, note, value, cls) {
    return '<div class="srow' + (cls ? ' ' + cls : '') + '"><div class="sk"><span class="nm">' + name + '</span>' + (note || '') + '</div>' +
      (value ? '<div class="sv">' + value + '</div>' : '') + '</div>';
  }
  const small = (t) => (t ? '<small>' + t + '</small>' : '');
  // A note: one shape, three levels (app.css .snote). 'info' (i): a fact; 'warn' (!): an override, a setting paused;
  // 'bad' (x): a step that didn't work. `html` is already escaped; attrs: more attributes, cls: more classes.
  const NOTE_IC = { info: 'info', warn: 'bang', bad: 'x' };
  // the one way an override is said: "Overridden by LARP_FRAME_RATE=60 in Advanced → Extra switches." (plain text)
  const overText = (line) => 'Overridden by ' + line + ' in Advanced → Extra switches.';
  function snote(level, html, attrs, cls) {
    return '<p class="snote' + (level === 'info' ? '' : ' is-' + level) + (cls ? ' ' + cls : '') + '"' + (attrs || '') + '>' +
      icon(NOTE_IC[level]) + '<span>' + html + '</span></p>';
  }
  // a small button; o: {cls, ic, spin, why (disabled, and why), data (more attributes), key}
  function sbtn(label, act, o) {
    o = o || {};
    return '<button class="btn sm' + (o.cls ? ' ' + o.cls : '') + '" type="button" data-act="' + act + '" data-key="' + (o.key || act) + '"' + (o.data || '') +
      (o.why ? ' aria-disabled="true" title="' + esc(o.why) + '"' : '') + '>' + (o.ic ? icon(o.ic, o.spin ? 'spin' : '') : '') + esc(label) + '</button>';
  }
  function togHTML(on, label, attrs, key, dis) {
    return '<span class="state" aria-hidden="true">' + (on ? 'On' : 'Off') + '</span><button class="tog" type="button" role="switch" aria-checked="' + on + '" aria-label="' + esc(label) +
      '" data-key="' + key + '" ' + attrs + (dis ? ' aria-disabled="true"' : '') + '><i></i></button>';
  }

  // the steps that wait for the game or the job on now
  function busyWhy(s) {
    const st = s.busy && s.busy.stage;
    if (!st) return '';
    return st === 'running' || st === 'starting' || st === 'compiling' ? 'Close the game first.' : 'Wait until the current job has finished.';
  }
  // The line at the top of a Settings pane while the game or a job keeps some of its controls dimmed: why, where every
  // one can see it (a dimmed list or slider takes no focus, and a tooltip waits for the mouse). Controls has its own.
  function paneWhy(s, html) {
    const st = s.busy && s.busy.stage;
    if (!st || cat === 'controls' || !/aria-disabled="true"|\sdisabled[\s>]/.test(html)) return '';
    const again = ' The dimmed options work again once ';
    if (st === 'running' || st === 'starting' || st === 'compiling') {
      return cat === 'display' ? 'The game is running. Change the dimmed options in its F10 menu, or here once it closes.' : 'The game is running.' + again + 'it closes.';
    }
    if (st === 'clearing') return 'Clearing the ' + cacheName(s.busy.what) + '.' + again + 'it finishes.';
    if (st === 'moving') return 'Moving the caches.' + again + 'the move finishes.';
    return 'LARPSLOP is busy.' + again + 'it finishes.';
  }
  // the cache folder's Change, Use the default and Move: not while the game runs, a job is on, the update goes in, or
  // a new folder is being checked (the host refuses them then too: CacheChangeBlocked)
  function cacheWhy(s) {
    const st = s.busy && s.busy.stage, c = s.caches || {};
    if (st === 'moving') return 'Wait until the caches have moved.';
    if (st === 'running' || st === 'starting' || st === 'compiling') return 'Close the game first.';
    if (st) return 'Wait until the current job has finished.';
    if (c.planning) return 'Wait until the new folder has been checked.';
    if (s.update && s.update.applying) return 'Wait until LARPSLOP has updated.';
    return '';
  }
  function moveBtn(s) {
    const c = s.caches || {}, on = !!c.planning || (s.busy && s.busy.stage === 'moving');
    const why = cacheWhy(s) || (s.save && (s.save.importing || s.save.backingUp) ? 'Wait until the saves are imported or backed up.' : '');
    return sbtn(c.planning ? 'Checking' : on ? 'Moving' : 'Move…', 'moveCaches', { ic: on ? 'spin' : '', spin: on, why: on ? (c.planning ? 'Checking the new folder.' : 'Moving the caches.') : why, key: 'move-caches' });
  }

  // Keep the visible choices short. The same rows are still indexed by Settings search. (The chevron at the right of
  // the group's name turns up while it is open: the menu's own, in place of the browser's triangle.)
  function options(id, title, body) {
    return '<details class="manual" id="' + id + '"><summary data-key="' + id + '">' + title + icon('chevD', 'sum-ic') + '</summary>' + body + '</details>';
  }
  const RESET = {
    game: 'Turns Minimize when the game starts back on and Automatic backups off. Your folders, existing backups, saves and shortcut stay as they are.',
    display: 'Restores the console, resolution, frame-rate cap and picture settings, including brightness. Extra switches stay in place.',
    controls: 'Restores input preferences and all key bindings for both layouts.',
    caches: 'Restores the size limit and compilation choices. Your cache files and folder stay in place.',
    advanced: 'Resets performance, troubleshooting and sound settings and removes Extra switches. Profiles and cache settings stay as they are.',
  };
  const profile = (action, name) => send('profile', { action, name });
  // (a reset, a clear, a delete: the destructive button everywhere, its yes filled in red)
  function resetButton(id, s) {
    return '<div class="reset-row">' + sbtn('Reset ' + resetName(id) + ' settings', 'resetCategory',
      { cls: 'danger', key: 'reset-' + id, data: ' data-category="' + id + '"', why: busyWhy(s) }) + '</div>';
  }
  const resetName = (id) => id === 'caches' ? 'Cache' : CATS.find((x) => x[0] === id)[1];
  function resetCategory(el) {
    const id = el.dataset.category, name = resetName(id);
    dialog({ title: 'Reset ' + name + ' settings?', lead: RESET[id], no: 'Cancel', yes: 'Reset', danger: true, onYes: () => profile('reset', id) });
  }
  function recommendation(s) {
    const r = rowsOf(s.compat), gb = r.vram && r.vram.gb;
    if (!(gb > 0) || !r.gpu || ['fail', 'unknown'].includes(r.gpu.status)) return '';
    return gb <= 8 ? 'Performance' : gb < 16 ? 'Balanced' : 'Quality';
  }
  const PRESETS = {
    Performance: '936p, Performance upscaling, textures two levels down',
    Balanced: '1080p, Balanced upscaling, textures one level down',
    Quality: '1440p, Quality upscaling, full textures',
  };
  function choosePreset() {
    const active = (S.profiles || {}).preset, suggested = recommendation(S);
    let name = PRESETS[active] ? active : suggested;
    const rows = Object.keys(PRESETS).map((key) => '<label class="preset-option"><input type="radio" name="preset" value="' + key + '"' +
      (key === name ? ' checked' : '') + '><span>' + key + (key === suggested ? ' · Recommended' : '') + small(PRESETS[key]) + '</span></label>').join('');
    dialog({ title: 'Graphics preset', no: 'Cancel', yes: 'Apply preset',
      body: rows + '<p class="dlg-note">All presets use automatic upscaling, 30 fps and 16:9. Applying one turns off frame generation and moving shadows.</p>' +
        ((S.settings.extra || '').trim() ? '<p class="dlg-warn">' + icon('bang') + '<span>Extra switches still override the preset.</span></p>' : ''),
      onOpen: (body) => {
        $('#dlg-yes').disabled = !PRESETS[name];
        body.onchange = (e) => { name = e.target.value; $('#dlg-yes').disabled = !PRESETS[name]; };
      },
      onYes: () => profile('preset', name),
    });
  }
  function manageProfiles() {
    const p = S.profiles || {}, names = p.names || [];
    // (Load and Restore bordered, as every row's action; Replace and Delete, which overwrite or remove, destructive)
    const item = (label, action, i) => sbtn(label, action, { data: ' data-i="' + i + '"', key: action + i,
      cls: action === 'replaceProfile' || action === 'deleteProfile' ? 'danger' : '' });
    dialog({ title: 'Settings profiles', wide: true, no: 'Close', yes: 'Save new profile',
      lead: 'Keep a named copy of your display, compilation and advanced settings, including Extra switches. Saves, folders and key bindings stay separate.',
      body: '<label class="ksearch"><input id="profile-name" maxlength="40" placeholder="New profile name" aria-label="New profile name"></label>' +
        (p.last ? srow('Last working settings', small(esc(atText(p.last))), item('Restore', 'restoreProfile', -1)) :
          '<p class="dlg-note">Last working settings become available when a normal session closes after at least 30 seconds of measured play.</p>') +
        names.map((name, i) => srow(esc(name), '', item('Load', 'loadProfile', i) + item('Replace', 'replaceProfile', i) + item('Delete', 'deleteProfile', i), 'profile-item')).join(''),
      onOpen: () => {
        const field = $('#profile-name'), yes = $('#dlg-yes');
        yes.disabled = true;
        field.oninput = () => { yes.disabled = !field.value.trim() || names.includes(field.value.trim()); };
        field.onkeydown = (e) => { if (e.key === 'Enter' && !yes.disabled) { e.preventDefault(); yes.click(); } };
      },
      onYes: () => profile('save', $('#profile-name').value.trim()),
    });
    $('#profile-name').focus();
  }
  // A profile's step, asked first. Cancel goes back to the list; so does the yes of Delete and Replace, which change the
  // list itself (the name gone at once, before the host's new state comes). Load and Restore change the settings and
  // close.
  function useProfile(el, action) {
    const name = (S.profiles.names || [])[Number(el.dataset.i)] || '';
    const title = { load: 'Load “' + name + '”?', replace: 'Replace “' + name + '”?', delete: 'Delete “' + name + '”?', restore: 'Restore last working settings?' };
    const lead = action === 'delete' ? 'Deletes this profile. This can’t be undone.' : action === 'replace' ? 'Overwrites the saved profile with your current settings.' :
      'Replaces your current display, compilation and advanced settings, including Extra switches.';
    const list = action === 'delete' || action === 'replace';
    dialog({ title: title[action], lead, yes: { load: 'Load', restore: 'Restore', delete: 'Delete', replace: 'Replace' }[action],
      danger: list, no: 'Cancel', onNo: manageProfiles,
      onYes: () => {
        profile(action, name);
        if (!list) return;
        if (action === 'delete' && S.profiles) S.profiles = Object.assign({}, S.profiles, { names: (S.profiles.names || []).filter((x) => x !== name) });
        manageProfiles();
      } });
  }

  function cacheSettings(s) {
    const c = s.caches || {}, b = s.busy, why = busyWhy(s);
    const clearing = b && b.stage === 'clearing' ? b.what : '';
    const moving = b && b.stage === 'moving';
    // (what to do, not only to wait: the game is closed from its own menu, or Stop on the home screen)
    const gameRuns = !!(b && /^(starting|compiling|running)$/.test(b.stage || ''));
    let h = moving ? '<p class="snote swhy" role="status">' + icon('spin', 'spin') + '<span>' + moveText(b) + '</span></p>'
          : why && !clearing ? snote('info', esc(gameRuns ? 'The game is running. Close it to clear or move the caches.' : why), ' role="status"', 'swhy') : '';
    if (c.error) h += snote('bad', esc(c.error));
    if (c.note) h += snote('info', esc(c.note));
    if (c.measureError) h += snote('bad', esc(c.measureError));
    const p = s.paths || {}, cwhy = cacheWhy(s);
    // (the row's actions, then its folder opened, last)
    h += srow('Cache folder', pathHTML(p.cache || '') +
      small('Change folder starts with an empty folder. Move copies the caches there, checks the copy, then deletes the old one.'),
      (p.cacheCustom ? sbtn('Use default', 'defaultCache', { cls: 'quiet', why: cwhy }) : '') +
      sbtn('Change folder…', 'pickCache', { why: cwhy }) + moveBtn(s) + (moving ? moveCancel(b, false) : '') +
      sbtn('Open', 'open', { ic: 'folder', data: ' data-what="cache"', key: 'open-cache', cls: 'quiet' }), 'col');
    // (old sizes stay on show, dimmed, while they are measured again; the rows marked 'sized' end their sizes on one line)
    const size = (x) => (x != null ? '<b class="csize' + (c.measuring ? ' is-stale' : '') + '">' + sizeText(x) + '</b>' : c.measuring ? '<b>Measuring</b>' : '');
    const clear = (what, act) => sbtn(clearing === what ? 'Clearing' : 'Clear', act,
      { cls: 'danger', ic: clearing === what ? 'spin' : '', spin: clearing === what,
        why: why || (clearing ? 'Wait until the current job has finished.' : '') || (c.planning ? 'Wait until the new folder has been checked.' : '') });
    // (the pipelines in a folder the Extra switches or the game's settings.ini name: measured there, never cleared here)
    const pdir = c.pipelinesDir || '';
    h += srow('Pipeline cache', small('Graphics compiled for your card and driver. Clearing it makes the next start slower.') +
      (pdir ? snote('info', 'It’s kept in ' + esc(pdir) + ', a folder named in Extra switches or the game’s settings.ini. Move and Clear leave it there.') : ''),
      size(c.pipelines) + (pdir ? sbtn('Clear', 'clearPipelines', { cls: 'danger', why: 'It is kept in a folder of your own. Delete the files there yourself.' }) : clear('pipelines', 'clearPipelines')), 'sized');
    h += srow('Shader cache', small('The game’s shaders, translated for the PC. Clearing it makes the next start slower.'), size(c.shaders) + clear('shaders', 'clearShaders'), 'sized');
    // (larp's store of what the game streams, decoded: <cache>\dstorage; it stops growing at its limit, Clear empties it)
    h += srow('Stream cache', small('Keeps game data already loaded and decoded. Clearing it doesn’t make shaders compile again.'),
      size(c.dstorage) + clear('dstorage', 'clearDstorage'), 'sized');
    // (<cache>\images: larp's patched copies of the game's program; no Clear, larp needs the one for this version)
    h += srow('Program cache', small('LARPSLOP’s patched copy of the game’s program, one for each game version.'), size(c.images), 'sized');
    // (the three together, and the drive they are on: free of its size; Refresh measures again)
    const drive = c.driveFree != null ? sizeText(c.driveFree) + ' free' + (c.driveSize != null ? ' of ' + sizeText(c.driveSize) : '') +
      ' on ' + (c.drive ? esc(c.drive) : 'its drive') : '';
    h += srow('All caches', small(drive + (c.measuredAt && !c.measuring ? (drive ? SEP : '') + 'Measured ' + esc(inLine(atText(c.measuredAt))) : '')),
      size(c.total) + sbtn(c.measuring ? 'Measuring' : 'Refresh', 'cacheSizes',
        { cls: 'quiet', ic: c.measuring ? 'spin' : 'refresh', spin: c.measuring, key: 'cache-sizes', why: moving ? 'Wait until the caches have moved.' : '' }), 'sized');
    // (no switch: larp takes three quarters of the processor threads. Maximum: LARP_PIPELINE_WORKERS = one for every
    // thread, 24 at most. Less memory: LARP_PIPELINE_MEMORY_CAP=1, no more than the PC's memory lets compile at once.
    // A LARP_PIPELINE_WORKERS line in the Extra switches wins over all three)
    const set = s.settings || {}, cmp = set.compileThreads === 'max' || set.compileThreads === 'memory' ? set.compileThreads : 'auto';
    const own = set.compileThreadsOwn || 0, most = set.compileThreadsMost || 0, over = set.compileThreadsExtra || '';
    const radio = (v, label) => '<button type="button" role="radio" data-value="' + v + '" data-key="compileThreads-' + v + '" aria-checked="' + (cmp === v) +
      '" tabindex="' + (cmp === v ? 0 : -1) + '">' + label + '</button>';
    h += '<div class="srow col"><div class="sk"><span class="nm" id="l-cmp">Compile threads</span>' +
      small('Automatic uses ' + (own ? own + ' threads' : 'most CPU threads') + '. Maximum uses ' + (most ? most : 'all available threads') +
        '. Choose Less memory if the game closes while compiling.') +
      (over ? snote('warn', esc(overText('LARP_PIPELINE_WORKERS=' + over))) : '') +
      '</div><div><div class="seg sm" role="radiogroup" aria-labelledby="l-cmp" data-set="compileThreads">' + radio('memory', 'Less memory') +
      radio('auto', 'Automatic') + radio('max', 'Maximum') + '</div></div></div>';
    h += srow('Keep playing while compiling', small('This can reduce pauses during play. New objects may appear up to 1.5 seconds late while their shaders compile. Turn this off to wait for them.'),
      togHTML(!!set.skipWhileCompiling, 'Keep playing while compiling', 'data-act="tog" data-set="skipWhileCompiling"', 'skipWhileCompiling'));
    // (LARP_DSTORAGE_CACHE_GB: the stream cache takes no more once it holds this much; 256 GB, larp's own, is no switch)
    const dsg = set.dstorageGb || '256', dsOver = set.dstorageGbExtra || '';
    const dsr = (v) => '<button type="button" role="radio" data-value="' + v + '" data-key="dstorageGb-' + v + '" aria-checked="' + (dsg === v) +
      '" tabindex="' + (dsg === v ? 0 : -1) + '">' + v + NB + 'GB</button>';
    h += '<div class="srow col"><div class="sk"><span class="nm" id="l-dsg">Stream cache limit</span>' +
      small('A lower limit stops the cache from growing past it. Clear it to free the space it already takes.') +
      (dsOver ? snote('warn', esc(overText('LARP_DSTORAGE_CACHE_GB=' + dsOver))) : '') +
      '</div><div><div class="seg sm" role="radiogroup" aria-labelledby="l-dsg" data-set="dstorageGb">' + dsr('32') + dsr('64') + dsr('128') + dsr('256') + '</div></div></div>';
    return h;
  }

  const PANES = {
    game: function (s) {
      const g = s.game || {}, p = s.paths || {}, sc = s.shortcut || {}, save = s.save || {};
      // (a folder without the game, or a step that failed: the host's words, under the folder)
      const err = s.setupError ? snote('bad', esc(setupWords(s.setupError))) : '';
      let h = srow('Game folder', (g.set ? pathHTML(g.dir || '') + small(g.version ? 'Your copy, version ' + esc(g.version) : '') : small('Not chosen yet.')) + err,
        sbtn(g.set ? 'Change folder…' : 'Choose folder…', 'pickGame'));
      h += srow('Desktop shortcut', '', togHTML(!!sc.exists, 'Desktop shortcut', 'data-act="shortcut"', 'shortcut'));
      const set = s.settings || {};
      h += srow('Minimize when the game starts', '',
        togHTML(set.minimizeOnPlay !== false, 'Minimize when the game starts', 'data-act="tog" data-set="minimizeOnPlay"', 'minimizeOnPlay'));
      // (the launcher's own words: Settings, the Log, System information and the dialogs; the home screen keeps its size.
      // Kept by the host as text_size, put on the page's <html>: applyTextSize)
      const tsz = TEXT_SIZES.indexOf(String(set.textSize)) >= 0 ? String(set.textSize) : '100';
      h += '<div class="srow col"><div class="sk"><span class="nm" id="l-tsz">Text size</span>' + small('Makes the words in Settings, the Log and dialogs larger.') + '</div>' +
        '<div><div class="seg sm" role="radiogroup" aria-labelledby="l-tsz" data-set="textSize">' + TEXT_SIZES.map((v) => '<button type="button" role="radio" data-value="' + v +
          '" data-key="textSize-' + v + '" aria-checked="' + (tsz === v) + '" tabindex="' + (tsz === v ? 0 : -1) + '">' + v + '%</button>').join('') + '</div></div></div>';
      // the saves: their folder, Open, Import (another build's saves, a copy of them, or a .zip of them). While the saves
      // folder is empty the first Play copies in the earlier launcher's saves, else the save shipped beside the launcher.
      const placed = save.here ? '' : save.earlier ? ' Your earlier saves are copied here when you first play.'
                   : save.bundled ? ' The included save is copied here when you first play.' : '';
      const iwhy = busyWhy(s) || (save.importing ? 'Wait until the saves are imported.' : '') || (save.backingUp ? 'Wait until the backup is saved.' : '');
      // how many, and the newest's time (counted by the host at the start, after a game and after an import)
      const have = save.count > 0 ? plural(save.count, 'save', 'saves') + (save.latest ? ', the newest from ' + inLine(atText(save.latest)) : '') + '. '
                 : save.count === 0 ? 'No saves yet. ' : '';
      const st = s.busy && s.busy.stage, gameOn = st === 'running' || st === 'starting' || st === 'compiling';
      const bwhy = gameOn ? 'Close the game first: it writes the saves while it runs.' : st === 'moving' ? 'Wait until the caches have moved.'
                 : save.importing ? 'Wait until the saves are imported.' : save.backingUp ? 'The backup is being saved.' : '';
      if (!s.privateTest) h += srow('Player data folder', pathHTML(p.profile || '') +
        small('Copy settings, saves, backups and logs to another drive. WebView starts fresh there. The original stays as a backup.'),
        sbtn('Copy and switch…', 'pickProfile', { ic: 'folder', why: iwhy || cacheWhy(s) }), 'col');
      h += srow('Saves', pathHTML(save.dir || '') + small(have + placed),
        (save.count > 0 || save.backups > 0 ? sbtn('Manage…', 'savesManage', { key: 'saves-manage', why: iwhy }) : '') +
        (save.count > 0 ? sbtn('Back up…', 'backupSaves', { ic: save.backingUp ? 'spin' : 'pkg', spin: save.backingUp, why: bwhy, key: 'saves-backup' }) : '') +
        sbtn('Import…', 'importSave', { ic: 'down', why: iwhy }) + sbtn('Open', 'open', { ic: 'folder', data: ' data-what="saves"', key: 'open-saves', cls: 'quiet' }), 'col');
      const keep = save.autoBackups || 0;
      // (the last automatic backup that failed: Play refused, in the host's words, until one is made or they are off)
      // (its pointer back to this row left out here)
      const autoErr = save.autoBackupError ? snote('bad', esc(save.autoBackupError.replace(/\s*Check Settings\b.*Automatic backups[^.]*\.\s*$/, ''))) : '';
      h += srow('Automatic backups', small('Keeps a copy of your saves before the game starts' + (s.privateTest ? '' : ' or an update installs') +
        '. Restore one from Manage.') + autoErr,
        '<div class="seg sm" role="radiogroup" aria-label="Automatic backups" data-set="autoBackups">' +
        [0, 3, 5, 10].map((k) => '<button type="button" role="radio" data-value="' + k + '" data-key="backups-' + k +
          '" aria-checked="' + (k === keep) + '" tabindex="' + (k === keep ? 0 : -1) + '">' + (k ? 'Keep ' + k : 'Off') + '</button>').join('') + '</div>', 'col');
      return h;
    },
    display: function (s) {
      const set = s.settings || {};
      const why = busyWhy(s);
      const preset = (s.profiles || {}).preset;
      let h = srow('Graphics preset', small('Choose a balance between speed and detail.'),
        sbtn(PRESETS[preset] ? preset : 'Choose…', 'choosePreset', { why }));
      let advanced = '';
      // one choice of a segmented setting: `key` the setting, `now` its value; `why`: it cannot be picked, and why
      const radio = (key, now, v, label, full, why) => {
        const on = now === v;
        return '<button type="button" role="radio" data-value="' + v + '" data-key="' + key + '-' + (v || 'own') + '" aria-checked="' + on + '" tabindex="' + (on ? 0 : -1) + '"' +
          (why ? ' aria-disabled="true" title="' + esc(why) + '"' : full ? ' title="' + full + '"' : '') + '>' + label + '</button>';
      };
      // (the console the game runs as: the Series X unless the Series S is picked and FSR or DLSS is here to draw it)
      const con = set.console === 'series-s' ? 'series-s' : 'series-x';
      const sBlocked = set.seriesSBlocked ? 'Series S needs FSR, DLSS or XeSS. ' + set.seriesSBlocked : '';      // (the host's whole sentences)
      advanced += '<div class="srow"><div class="sk"><span class="nm" id="l-con">Console</span>' +
        small('Series S uses less memory and lowers detail.' +
          (sBlocked ? ' ' + esc(sBlocked) : '')) + '</div>' +
        '<div class="sv"><div class="seg sm" role="radiogroup" aria-labelledby="l-con" data-set="console">' + radio('console', con, 'series-x', 'Series X') +
        radio('console', con, 'series-s', 'Series S', '', sBlocked) + '</div></div></div>';
      // (the sizes larp takes; none picked: the game's own, or the one set in its F10 menu. The ultrawide sizes only with
      // Native ultrawide on, as a Series X: LARP_NATIVE_ULTRAWIDE=1, Game.cs Switches.NativeUltrawide)
      const uwSizes = ['3440x1440', '5120x1440', '3840x1200'];
      const uwWhy = con === 'series-s' ? 'Choose Series X under Console to use it.' : '';
      const uw = set.hasUltrawide !== false && !!set.nativeUltrawide && !uwWhy;
      // (a size saved that isn't listed here is one larp is never given, Game.cs: shown as what runs, the default)
      const sizes = ['2560x1440', '1920x1080', '1664x936', '1280x720'].concat(uw ? uwSizes : []);
      const size = sizes.indexOf(set.resolution || '') >= 0 ? set.resolution : '';
      h += '<div class="srow col"><div class="sk"><span class="nm" id="l-res">Resolution</span>' +
        small(set.resolutionExtra ? esc(overText('LARP_RESOLUTION=' + set.resolutionExtra)) : uw ? 'Ultrawide resolutions are on.' : 'Default follows the in-game setting.') + '</div>' +
        '<div><div class="seg sm" role="radiogroup" aria-labelledby="l-res" data-set="resolution">' + radio('resolution', size, '', 'Default') +
        radio('resolution', size, '2560x1440', '1440p', '2560 × 1440') + radio('resolution', size, '1920x1080', '1080p', '1920 × 1080') +
        radio('resolution', size, '1664x936', '936p', '1664 × 936') + radio('resolution', size, '1280x720', '720p', '1280 × 720') +
        (uw ? radio('resolution', size, '3440x1440', '3440 × 1440', '21:9') + radio('resolution', size, '5120x1440', '5120 × 1440', '32:9') +
          radio('resolution', size, '3840x1200', '3840 × 1200', '32:10') : '') + '</div></div></div>';
      // (LARP_NATIVE_ULTRAWIDE=1, off unless turned on: the game draws at an ultrawide size picked above; larp fills the
      // screen with it only once DLSS, FSR or XeSS shows it is native, else it keeps 16:9 between bars)
      if (set.hasUltrawide !== false) advanced += srow('Native ultrawide', small(uwWhy ? esc(uwWhy) : 'Adds ultrawide sizes to Resolution. Needs Series X and an upscaler. Menus stay centered. Experimental.'),
        togHTML(uw, 'Native ultrawide', 'data-act="tog" data-set="nativeUltrawide"' + (uwWhy ? ' title="' + esc(uwWhy) + '"' : ''), 'nativeUltrawide', !!uwWhy));
      // (the caps the game itself offers; 30 unless another is picked. A LARP_FRAME_RATE line in the Extra switches wins)
      const rate = set.frameRate || '30', over = set.frameRateExtra || '';
      const overNote = over ? snote('warn', esc(overText('LARP_FRAME_RATE=' + over))) : '';
      h += srow('<span id="l-fps">Frame-rate cap</span>', overNote,
        '<div class="seg sm" role="radiogroup" aria-labelledby="l-fps" data-set="frameRate">' + radio('frameRate', rate, '30', '30 fps') +
        radio('frameRate', rate, '40', '40 fps') + radio('frameRate', rate, '60', '60 fps') + '</div>');
      // ---- upscaling and frame generation: larp's picture settings in the game's settings file (the F10 menu's too),
      // written only while the game is closed, as Controls; an Extra switch for one wins over it for the run
      const c = ctl(s), shWhy = c.running ? 'The game is running: change this in its F10 menu.' : '';
      const pic = c.picture || {}, up = set.upscalers || {}, px = set.pictureExtra || {};
      const pv = (k) => pic[k] || 'default';
      // a picture setting's choices: [value, label, title, why]; `why` (or the game running) makes one unpickable,
      // unless it is the one set
      const pseg = (k, label, choices, note) => {
        const now = pv(k);
        const override = px[k] ? snote('warn', esc(overText(px[k]))) : '';
        return srow('<span id="l-' + k + '">' + label + '</span>', note + override,
          '<div class="seg sm" role="radiogroup" aria-labelledby="l-' + k + '" data-seg="pic-' + k + '">' +
          choices.map((x) => radio('pic-' + k, now, x[0], x[1], x[2] || '', now === x[0] ? '' : shWhy || x[3] || '')).join('') + '</div>',
          k === 'motion_blur' || k === 'frame_generation' ? '' : 'col');
      };
      const noDlss = 'DLSS needs an NVIDIA RTX card and its file (nvngx_dlss.dll) beside larp.exe.';
      const noFsr = 'The fsr folder that comes with LARPSLOP isn’t beside larp.exe. Download LARPSLOP again.';
      const noXess = 'The xess folder that comes with LARPSLOP isn’t beside larp.exe. Download LARPSLOP again.';
      const isS = con === 'series-s';
      advanced += pseg('upscaler', 'Upscaler', [
        ['default', 'Automatic', 'DLSS where the card has it, else FSR'],
        ['fsr', 'FSR', 'AMD FidelityFX Super Resolution', up.fsr === false ? noFsr : ''],
        ['dlss', 'DLSS', 'NVIDIA DLSS', up.dlss ? '' : noDlss],
        ['xess', 'XeSS', 'Intel XeSS: runs on any card', up.xess === false ? noXess : ''],
        ['off', 'Off', 'The game’s own upscaler', isS ? 'Series S needs FSR, DLSS or XeSS for a visible picture.' : ''],
      ], small('Automatic uses DLSS when available, otherwise FSR.'));
      // (LARP_FSR_VERSION: which of the FSR upscalers AMD's runtime offers; Automatic, no switch, takes its newest: FSR 4
      // where the card's driver has it. Only while FSR upscales.)
      const upPick = effectiveUpscaler(s), fsrUp = upPick === 'fsr' || (upPick === 'default' && !up.dlss);
      const fvNow = set.fsrVersion || 'auto', fvOver = set.fsrVersionExtra || '';
      const fvWhy = shWhy || (!fsrUp ? 'Choose FSR under Upscaler first.' : up.fsr === false ? noFsr : '');
      const previous = lastGame(s);
      const seen = s.busy && s.busy.fsr ? 'This session used ' + s.busy.fsr : previous && previous.fsr ? 'Last session · ' + previous.fsr : '';
      const fvr = (v, label, title) => radio('fsrVersion', fvNow, v, label, title, fvNow === v ? '' : fvWhy);
      advanced += '<div class="srow col' + (fsrUp ? '' : ' is-off') + '"><div class="sk"><span class="nm" id="l-fsrv">FSR version</span>' +
        small(fvWhy || 'Automatic uses the newest version the driver offers.') +
        small(esc(seen)) +
        (fvOver ? snote('warn', esc(overText('LARP_FSR_VERSION=' + fvOver))) : '') +
        '</div><div><div class="seg sm" role="radiogroup" aria-labelledby="l-fsrv" data-set="fsrVersion">' + fvr('auto', 'Automatic', 'The newest FSR your driver has') +
        fvr('4', 'FSR 4', 'Request the first FSR 4.x version available for this card') + fvr('3.1', 'FSR 3.1', 'Request FSR 3.1') + '</div></div></div>';
      const upOff = upPick === 'off', offWhy = upOff ? 'The upscaler is off.' : '';
      advanced += pseg('upscaler_mode', 'Upscaler quality', [
        ['quality', 'Quality', 'Draws at two thirds of the size', offWhy], ['balanced', 'Balanced', 'Draws at 58% of the size', offWhy],
        ['performance', 'Performance', 'Draws at half the size', offWhy], ['ultra performance', 'Ultra performance', 'Draws at a third of the size', offWhy],
      ].map((x) => (pv('upscaler_mode') === 'default' && x[0] === 'quality' ? ['default'].concat(x.slice(1)) : x)),
        small('Quality favors detail. Performance favors speed.'));
      // (sharpening: off or 0.1 to 1; the slider's 0 is off. Its value is no part of the HTML, so its own save does not
      // draw the pane again under the pointer: fillSettings sets it)
      advanced += srow('<span id="l-sharp">Sharpening</span>', small(offWhy) +
        (px.upscaler_sharpening ? snote('warn', esc(overText(px.upscaler_sharpening))) : ''),
        '<span class="range"><input type="range" min="0" max="1" step="0.1" data-in="sharp" data-key="sharp" data-dec="1" data-zero="Off" aria-labelledby="l-sharp"' +
        (shWhy || upOff ? ' disabled title="' + esc(shWhy || 'The upscaler is off.') + '"' : '') + '><output data-out="sharp" aria-hidden="true"></output></span>', upOff ? 'is-off' : '');
      // (frame generation: FSR supplies the midpoint, FSR hybrid adds quarter frames at 4x. DLSS makes as many as the
      // card's NGX offers, up to three (4x). XeSS's (crates\larp-gpu\src\xefg.rs) is Intel's own swap chain, made when the
      // game starts, and makes as many as Intel's runtime offers on the card; it needs libxess_fg.dll and libxell.dll in
      // xess\ (up.xessFg). The generator is the one picked; Automatic: DLSS where its frame generation is here (an RTX card
      // and nvngx_dlssg.dll: up.dlssFg), else FSR. A picked generator that isn't here makes nothing: larp does not swap it
      // for another. A count above the generator's most runs at its most; the setting is kept as saved.)
      const gen = pv('frame_generator'), dlssFg = !!(up.dlss && up.dlssFg), fsrFg = up.fsr !== false, xessFg = !!up.xessFg;
      const hybrid = gen === 'fsr hybrid';
      const runs = hybrid ? 'fsr' : gen === 'dlss' || gen === 'fsr' || gen === 'xess' ? gen : dlssFg ? 'dlss' : 'fsr';
      const noDlssFg = 'DLSS frame generation needs an NVIDIA RTX card and its file (nvngx_dlssg.dll) beside larp.exe or beside nvngx_dlss.dll.';
      const noFsrFg = 'FSR frame generation needs the fsr folder that comes with LARPSLOP beside larp.exe. Download LARPSLOP again.';
      const noXessFg = 'XeSS frame generation needs libxess_fg.dll and libxell.dll in the xess folder that comes with LARPSLOP. Download LARPSLOP again.';
      const genWhy = runs === 'dlss' ? (dlssFg ? '' : noDlssFg) : runs === 'xess' ? (xessFg ? '' : noXessFg) : (fsrFg ? '' : noFsrFg);
      const fgWhy = upOff ? 'Frame generation needs an upscaler: FSR, DLSS or XeSS.' : genWhy;
      // (XeSS on a card that isn't Intel's: Intel's runtime makes one picture there, xess_fg_developer_guide, Requirements)
      const gpuRow = rowsOf(s.compat).gpu, xessOne = runs === 'xess' && !!(gpuRow && gpuRow.vendorId) && gpuRow.vendorId !== '0x8086';
      const manyWhy = fgWhy || (hybrid ? 'FSR Hybrid supports 2x and 4x.'
        : runs === 'fsr' ? 'For experimental 4x, choose FSR Hybrid under Advanced graphics → Frame generator.'
        : xessOne ? 'On AMD and NVIDIA cards, XeSS adds one generated frame between real frames (2x at most). Intel Arc cards can use 3x and 4x.' : '');
      // (a saved count the generator can't make: kept, and said what runs instead)
      const fgNow = pv('frame_generation'), fgOn = fgNow !== 'default' && fgNow !== 'off';
      // Extra switches override the saved choices. pseg shows those values separately.
      const fgOverridden = px.frame_generation || px.frame_generator || px.upscaler;
      const fgRuns = !fgOn || fgOverridden ? '' : fgWhy ? 'Set to ' + fgNow + '. ' + fgWhy
                   : hybrid ? (fgNow === '3x' ? 'Set to 3x. FSR Hybrid uses 2x for this setting.' : '')
                   : runs === 'fsr' && fgNow !== '2x' ? 'Set to ' + fgNow + '. Standard FSR runs at 2x.'
                   : xessOne && fgNow !== '2x' ? 'Set to ' + fgNow + ', but XeSS runs at 2x on this card.' : '';
      const fgRunsNote = fgRuns ? snote('warn', esc(fgRuns + ' The setting is kept.')) : '';
      const evidence = s.busy || previous;
      const generatorSeen = evidence && (evidence.generator || evidence.rates) ? small(esc((s.busy ? 'This session' : 'Last session') +
        (evidence.generator ? ' · Frame generator ' + evidence.generator : '') +
        (evidence.rates ? ' · Last sample ' + evidence.rates + '. Present calls count submissions to the swap chain. Displayed FPS can differ.' : ''))) : '';
      const limit = !fgWhy && !fgRuns && (runs === 'fsr' || xessOne) ? ' ' + manyWhy : '';
      const hybridNote = hybrid && fgNow === '4x' ? snote('warn', 'Experimental. Two motion frames surround the FSR midpoint. This uses more video memory and can cause ghosting or extra input delay. Select 2x to disable it.') : '';
      h += pseg('frame_generation', 'Frame generation', [
        ['off', 'Off', ''], ['2x', '2x', 'One generated frame between each pair of real frames', fgWhy],
        ['3x', '3x', 'Two generated frames between each pair of real frames, with DLSS or XeSS where the card offers it', manyWhy],
        ['4x', '4x', hybrid ? 'Experimental FSR midpoint with two motion-compensated frames' : 'Three generated frames with supported DLSS or XeSS hardware', hybrid ? fgWhy : manyWhy],
      ].filter((x) => !x[3] || x[0] === fgNow || x[0] === '2x').map((x) => (fgNow === 'default' && x[0] === 'off' ? ['default'].concat(x.slice(1)) : x)),
        small(fgWhy && !fgOn ? 'Requires an upscaler and a frame generator in Advanced graphics.' : 'Smoother motion, more input delay.' + limit) + fgRunsNote + hybridNote + generatorSeen);
      // (two generators here, or a generator picked earlier: Automatic stays reachable. XeSS is never Automatic's pick.)
      if (fsrFg || xessFg || gen !== 'default' || px.frame_generator) advanced += pseg('frame_generator', 'Frame generator', [
        ['default', 'Automatic', 'Uses DLSS when available, otherwise FSR'], ['dlss', 'DLSS', '', dlssFg ? '' : noDlssFg], ['fsr', 'FSR', '', fsrFg ? '' : noFsrFg],
        ['fsr hybrid', 'FSR Hybrid', 'Experimental 4x with additional motion interpolation', fsrFg ? '' : noFsrFg],
        ['xess', 'XeSS', 'Intel XeSS frame generation, set up when the game starts', xessFg ? '' : noXessFg],
      ], small('Automatic uses DLSS when available, otherwise FSR. To try 4x on AMD, choose FSR Hybrid here, then 4x under Frame generation. Restart to switch to or from XeSS.'));
      // (larp turns the game's own TAA off while FSR or DLSS upscales, unless the game's settings set it; on: LARP_KEEP_GAME_TAA=1)
      advanced += srow('Game’s own anti-aliasing', small('Adds the game’s anti-aliasing on top of the upscaler.'),
        togHTML(!!set.keepGameTaa, 'Game’s own anti-aliasing', 'data-act="tog" data-set="keepGameTaa"', 'keepGameTaa'));

      advanced += pseg('texture_detail', 'Texture detail', [
        ['full', 'Full', 'The textures the game asks for'], ['1 level down', '1 level down', 'About 75% less video memory for the nearest textures'],
        ['2 levels down', '2 levels down', 'Coarser still, for cards of 6 GB and less'],
      ].map((x) => (pv('texture_detail') === 'default' && x[0] === 'full' ? ['default'].concat(x.slice(1)) : x)),
        small('Lower this to reduce video memory use.'));
      advanced += srow('Ray-traced moving shadows', small('Turn off to reduce stuttering.'),
        togHTML(c.movingShadows !== false, 'Ray-traced moving shadows', 'data-act="ctog" data-ctl="rt_dynamic_shadows"' +
          (shWhy ? ' title="' + esc(shWhy) + '"' : ''), 'movingShadows', !!shWhy));
      h += pseg('motion_blur', 'Motion blur', [['default', 'Default'], ['on', 'On'], ['off', 'Off']], '');
      // (gamma: 0 to 30; the game's own is 15. Its value is set by fillSettings, as Sharpening's)
      h += srow('<span id="l-gamma">Brightness</span>', '',
        '<span class="range"><input type="range" min="0" max="30" step="1" data-in="gamma" data-key="gamma" data-dec="0" aria-labelledby="l-gamma"' +
        (shWhy ? ' disabled title="' + esc(shWhy) + '"' : '') + '><output data-out="gamma" aria-hidden="true"></output></span>');
      // (larp's own switch in the game's settings file, the F10 menu's and F7's too; written only while the game is closed)
      h += srow('First-person view', small('Press F7 to switch in game.'),
        togHTML(!!c.firstPerson, 'First-person view', 'data-act="ctog" data-ctl="first_person"' + (shWhy ? ' title="' + esc(shWhy) + '"' : ''), 'firstPerson', !!shWhy));

      // (LARP_SKIP_INTRO=1: the intro movie alone, not the logos or the menu's movies)
      h += srow('Skip the intro', '',
        togHTML(!!set.skipIntro, 'Skip the intro', 'data-act="tog" data-set="skipIntro"', 'skipIntro'));
      // (LARP_STRETCH=1; off, a picture of another shape than the window's is drawn with bars)
      advanced += srow('Stretch to fill', small('Fills the screen by stretching the image instead of showing black bars.'),
        togHTML(!!set.stretch, 'Stretch to fill', 'data-act="tog" data-set="stretch"', 'stretch'));
      // (LARP_BORDERLESS=1, on unless turned off: the window starts borderless over its monitor; Alt+Enter still switches)
      h += srow('Borderless full screen', small('Switch with Alt+Enter.'),
        togHTML(set.borderless !== false, 'Borderless full screen', 'data-act="tog" data-set="borderless"', 'borderless'));
      // (LARP_NO_TEARING=1: a swap chain without tearing and a composed borderless window)
      advanced += srow('Black-screen fix', small('Try this if the screen goes black in full screen. It can add input delay.'),
        togHTML(!!set.noTearing, 'Black-screen fix', 'data-act="tog" data-set="noTearing"', 'noTearing'));
      advanced += srow('Performance panel', small('Press F9 to toggle. Game FPS comes first. With frame generation, the number in brackets includes generated frames.'),
        togHTML(!!set.perfPanel, 'Performance panel', 'data-act="tog" data-set="perfPanel"', 'perfPanel'));
      return h + options('advanced-graphics', 'Advanced graphics', advanced);
    },
    controls: function (s) {
      const c = ctl(s), pc = c.layout !== 'pad';
      // while the game runs: nothing here changes (larp would write over it), and every control says why
      const why = c.running ? RUNNING : '';
      const off = (w) => (w ? ' aria-disabled="true" title="' + esc(w) + '"' + (c.running ? ' aria-describedby="ctl-why"' : '') : '');
      const radio = (seg, now, v, label, w, full) => '<button type="button" role="radio" data-value="' + v + '" data-key="' + seg + '-' + v + '" aria-checked="' + (now === v) +
        '" tabindex="' + (now === v ? 0 : -1) + '"' + (w ? off(w) : full ? ' title="' + full + '"' : '') + '>' + label + '</button>';
      let h = c.running ? snote('info', esc(RUNNING), ' id="ctl-why" role="status"', 'swhy') : '';
      if (c.error) h += snote('bad', esc(ctlError(c.error)), c.error.detail ? ' title="' + esc(c.error.detail) + '"' : '', 'ctl-err');
      h += '<div class="srow col"><div class="sk"><span class="nm" id="l-kbl">Keyboard layout</span>' +
        small(pc ? 'Separate keys for walking, driving, flying and the map.' : 'Each key acts as a controller button, on foot and in vehicles.') + '</div>' +
        '<div><div class="seg sm" role="radiogroup" aria-labelledby="l-kbl" data-seg="kbLayout">' + radio('kbl', c.layout, 'pc', 'PC keys and mouse', why) +
        radio('kbl', c.layout, 'pad', 'Controller keys', why) + '</div></div></div>';
      // (a row's name greys only where it does not apply: the mouse's rows while mouse look is off, steering ease with pad keys;
      // while the game runs every control is dimmed instead, and the note at the top says why)
      const noMouse = why || (c.mouseLook ? '' : 'Mouse look is off.');
      h += srow('Mouse look', small('Use the mouse to turn the camera.'),
        togHTML(c.mouseLook, 'Mouse look', 'data-act="ctog" data-ctl="mouse_look"' + (why ? off(why) : ''), 'mouseLook'));
      let advanced = srow('Raw mouse look', small(c.mouseLook ? 'Use mouse movement directly. Turn off to emulate a controller stick.' : 'Mouse look is off.'),
        togHTML(c.rawMouse, 'Raw mouse look', 'data-act="ctog" data-ctl="raw_mouse"' + (noMouse ? off(noMouse) : ''), 'rawMouse'), c.mouseLook ? '' : 'is-off');
      h += srow('<span id="l-sens">Look sensitivity</span>', small(c.mouseLook ? '1.00 is the default.' : 'Mouse look is off.'),
        '<span class="range"><input type="range" min="0.25" max="3" step="0.05" data-in="sens" data-key="sens" aria-labelledby="l-sens"' +
        (noMouse ? ' disabled title="' + esc(noMouse) + '"' : '') + '><output data-out="sens" aria-hidden="true"></output></span>', c.mouseLook ? '' : 'is-off');
      h += srow('Invert vertical look', small(c.mouseLook ? 'Moving the mouse forward looks down.' : 'Mouse look is off.'),
        togHTML(c.invert, 'Invert vertical look', 'data-act="ctog" data-ctl="mouse_invert"' + (noMouse ? off(noMouse) : ''), 'mouseInvert'), c.mouseLook ? '' : 'is-off');
      // steering ease: the PC layout's steer keys in a vehicle
      const noEase = why || (pc ? '' : 'Only with PC keys and mouse.');
      advanced += '<div class="srow col' + (pc ? '' : ' is-off') + '"><div class="sk"><span class="nm" id="l-ease">Steering ease</span>' +
        small('How long Steer left and Steer right take to reach full steering.' + (pc ? '' : ' Only with PC keys and mouse.')) + '</div>' +
        '<div><div class="seg sm" role="radiogroup" aria-labelledby="l-ease" data-seg="ease" data-now="' + esc(msNow(c.steeringEase)) + '">' +
        EASES.map((v) => radio('ease', c.steeringEase, v, v === 'off' ? 'Off' : v + NB + 'ms', noEase)).join('') + '</div></div></div>';
      // throttle ease: the PC layout's throttle key in a vehicle, so a tapped key holds part throttle
      advanced += '<div class="srow col' + (pc ? '' : ' is-off') + '"><div class="sk"><span class="nm" id="l-tease">Throttle ease</span>' +
        small('How long it takes to reach full throttle or slow down.' + (pc ? '' : ' Only with PC keys and mouse.')) + '</div>' +
        '<div><div class="seg sm" role="radiogroup" aria-labelledby="l-tease" data-seg="tease" data-now="' + esc(msNow(c.throttleEase)) + '">' +
        TEASES.map((v) => radio('tease', c.throttleEase, v, v === 'off' ? 'Off' : v + NB + 'ms', noEase)).join('') + '</div></div></div>';
      // the vehicle camera: when the game turns it back behind the vehicle
      advanced += '<div class="srow col"><div class="sk"><span class="nm" id="l-vcam">Vehicle camera</span>' +
        small('When the camera turns back behind the vehicle. After mouse look waits until the mouse has been still for 1.5 seconds.') + '</div>' +
        '<div><div class="seg sm" role="radiogroup" aria-labelledby="l-vcam" data-seg="vcam">' +
        VCAM.map((p) => radio('vcam', c.vehicleCamera, p[0], p[1], why)).join('') + '</div></div></div>';
      // button prompts: the pictures of the buttons in the game, chosen as it starts
      h += '<div class="srow col"><div class="sk"><span class="nm" id="l-prompts">Button prompts</span>' +
        small('Automatic matches the keyboard or controller connected when the game starts.') + '</div>' +
        '<div><div class="seg sm" role="radiogroup" aria-labelledby="l-prompts" data-seg="prompts">' +
        PROMPTS.map((p) => radio('prompts', c.prompts, p[0], p[1], why)).join('') + '</div></div></div>';
      if (c.running) capture = null;
      return h + options('advanced-input', 'Advanced controls', advanced) + keysHTML(c, why);
    },
    advanced: function (s) {
      const set = s.settings || {};
      const safeWhy = s.firstStart ? 'Finish setup first.' : busyWhy(s) || playWhy(s);
      // (why Play once is dimmed, where every one can see it: a job or the game is said by the line at the top, paneWhy)
      const safeSay = safeWhy && !(s.busy && s.busy.stage) ? snote('info', esc(safeWhy.replace(/[^.!?]$/, '$&.')), ' id="safe-why"') : '';
      let h = srow('Safe start', small('Start the game once without Extra switches or troubleshooting settings' + safeWith(s) + '.') + safeSay,
        sbtn('Play once', 'playSafe', { ic: 'play', why: safeWhy, data: safeSay ? ' aria-describedby="safe-why"' : '' })) +
        srow('Settings profiles', small('Save a setup or restore the last working settings.'), sbtn('Manage…', 'profiles', { why: busyWhy(s) })) +
        srow('System information', small('Ctrl+I opens it from anywhere.'), sbtn('View', 'drawer', { key: 'system-info', data: ' data-drawer="pc" aria-controls="d-pc"' }));
      // (no group name over the performance switches: the pane's rows run on, and the groups below are named by their
      // own headers that open)
      const compatibility = !!set.compatibilityMode;
      const why = compatibility
        ? 'Automatic tuning is paused. Turn this off to resume.'
        : 'Pause automatic tuning if textures flicker or the game crashes.';
      if (set.hasCompatibility !== false) h += srow('Compatibility mode', small(why + ' Changing it can make the next start take longer while shaders rebuild.'),
        togHTML(compatibility, 'Compatibility mode', 'data-act="tog" data-set="compatibilityMode"', 'compatibilityMode'));
      if (set.hasRx7900Xt || set.rx7900XtTuning) {
        const label = 'RX 7900 XT optimizations';
        const saved = !!set.rx7900XtTuning;
        let help = 'Experimental shader and memory optimizations for the 20 GB model. Changing it can make the next start take longer while shaders rebuild.';
        if (!set.hasRx7900Xt) help = 'Only applies to the 20 GB RX 7900 XT.';
        if (compatibility) help = saved ? 'Paused by Compatibility mode. Turn that mode off to resume.' : 'Turn off Compatibility mode to try this setting.';
        h += srow(label, small(help), togHTML(saved && !compatibility, label,
          'data-act="tog" data-set="rx7900XtTuning"', 'rx7900XtTuning', compatibility));
      }
      if (set.hasSpeedUps) {
        const label = 'Speed-ups';
        let help = 'Gives the game priority while you play and speeds up lighting on AMD cards. Changing it rebuilds some shaders, so the next start takes longer.';
        if (compatibility) help = 'Paused by Compatibility mode. Turn that mode off to resume.';
        h += srow(label, small(help), togHTML(!!set.speedUps && !compatibility, label,
          'data-act="tog" data-set="speedUps"', 'speedUps', compatibility));
      }
      h += options('cache-options', 'Caches', cacheSettings(s) + resetButton('caches', s));
      let troubleshooting = '';
      // (LARP_D3D12_DRED=1 in every run while on; the stage after a card crash offers it for one run)
      troubleshooting += srow('Crash data', small('Records more detail when the graphics card crashes. Turn it off once a crash has been recorded.'), togHTML(!!set.dred, 'Crash data', 'data-act="tog" data-set="dred"', 'dred'));
      // (LARP_AUDIO_LOCK=1)
      troubleshooting += srow('Keep the sound in memory', small('Use up to 1 GB of memory to prevent crackling during long sessions.'),
        togHTML(!!set.audioLock, 'Keep the sound in memory', 'data-act="tog" data-set="audioLock"', 'audioLock'));
      // (LARP_DSP_CONVOLVE=0; LARP_DSP_GAIN)
      troubleshooting += srow('Phone and TV sound', small('Turn off to mute crackling from calls and TVs.'),
        togHTML(!set.dspConvolveOff, 'Phone and TV sound', 'data-act="tog" data-set="dspConvolveOff" data-invert="1"', 'dspConvolve'));
      // (a loudness saved that isn't listed is never passed to larp, Game.cs DspGains: the game's own runs)
      const gain = /^(0\.5|0\.75|1\.5)$/.test(set.dspGain || '') ? set.dspGain : '1', gr = (v, label) => '<button type="button" role="radio" data-value="' + v + '" data-key="dspGain-' + v + '" aria-checked="' + (gain === v) +
        '" tabindex="' + (gain === v ? 0 : -1) + '"' + (set.dspConvolveOff ? ' aria-disabled="true" title="Phone and TV sound is off."' : '') + '>' + label + '</button>';
      troubleshooting += '<div class="srow col' + (set.dspConvolveOff ? ' is-off' : '') + '"><div class="sk"><span class="nm" id="l-dspg">Phone and TV loudness</span>' +
        small('Lower it if that sound clips or is too loud. 100% is the game’s own level.') + '</div><div><div class="seg sm" role="radiogroup" aria-labelledby="l-dspg" data-set="dspGain">' +
        gr('0.5', '50%') + gr('0.75', '75%') + gr('1', '100%') + gr('1.5', '150%') + '</div></div></div>';
      // (LARP_AGILITY=system)
      troubleshooting += srow('Windows’ own DirectX 12', small('Uses the DirectX 12 that comes with Windows, to diagnose crashes. The game may need the one that comes with LARPSLOP.'), togHTML(!!set.agilitySystem, 'Windows’ own DirectX 12', 'data-act="tog" data-set="agilitySystem"', 'agilitySystem'));

      h += options('troubleshooting', 'Troubleshooting', troubleshooting);
      // ---- the Extra switches (the box's text and its note are filled in by fillSettings, so typing is never cut off)
      const ins = set.insertable || [];
      h += options('manual-options', 'Extra switches<span id="manual-status"></span>',
        '<div class="srow col"><div class="sk"><label class="nm" for="set-extra">Switches</label>' +
        small('For testing. Enter one LARP_NAME=value per line. Delete a line to go back to the default. Compatibility mode pauses the performance switches.') + '</div>' +
        '<textarea class="code" id="set-extra" data-in="extra" data-key="extra" spellcheck="false" rows="4" placeholder="LARP_PIPELINE_WORKERS=1" aria-describedby="extra-note"></textarea>' +
        '<p class="snote is-warn" id="extra-note" role="status" hidden></p><div>' + sbtn('Find a switch…', 'findSwitch', { ic: 'search' }) + '</div>' +
        (ins.length ? '<label class="ins"><span>Common switches</span><select data-in="insert" data-key="insert" aria-label="Add a switch to the box">' +
          '<option value="">Choose one…</option>' + ins.map((i) => '<option value="' + esc(i.line) + '">' + esc(i.line) + ': ' + esc(i.say) + '</option>').join('') +
          '</select></label>' : '') + '</div>');
      return h;
    },
    about: function (s) {
      const u = s.update || {};
      return '<div class="about"><p class="about-name">' + $('#wordmark').innerHTML + '</p>' +
        '<p class="about-say">Runs your own Xbox Series X copy of the game on Windows. No game files come with it.</p></div>' +
        srow('Version', updNote(s), '<b>' + esc(s.version || '') + '</b>' + updButton(s)) +
        srow('Automatic updates', small(u.cant === 'private' ? 'This private test copy stays on its current build. Its settings, saves and cache are in TestProfile beside the launcher.'
          : u.cant === 'source' ? 'This LARPSLOP was built from source. Update it with git.'
          : u.cant === 'readonly' ? 'Windows doesn’t let LARPSLOP write in its folder, so it can only tell you when a new version is out. Move the folder somewhere of your own, such as Documents.'
          : u.cant === 'renamed' ? 'This launcher’s file isn’t called larpslop.exe, so it can only tell you when a new version is out. Rename it to larpslop.exe to get updates.'
          : 'Each time LARPSLOP opens, it checks for a new version and downloads it. That version installs the next time LARPSLOP opens. Only a version signed with LARPSLOP’s key is installed.'),
          togHTML(!!u.auto && !u.cant, 'Automatic updates', 'data-act="tog" data-set="autoUpdate"', 'autoUpdate', !!u.cant)) +
        (u.cant === 'private' ? '' : srow('Release notes', small('What changed in this version' + (u.currentNotes ? '.' : '. Opens the release page.')),
          sbtn('What’s new in ' + (s.version || ''), 'whatsNew', { ic: u.currentNotes ? 'info' : 'ext', key: 'whats-new' }))) +
        srow('Made by', '', '<b>The LARPSLOP contributors</b>') +
        srow('License', small('Free software.'), '<b>GNU GPL 3.0 or later</b>') +
        srow('Logs folder', '', sbtn('Open', 'open', { ic: 'folder', data: ' data-what="logs"', key: 'open-logs', cls: 'quiet' }));
    },
  };

  // the Version row's note: where updates are, in one line, and what went wrong under it
  function updNote(s) {
    const u = s.update || {}, v = esc(u.version || '');
    let t;
    if (u.applying) t = 'Installing ' + v;
    else if (u.stage === 'downloading') t = 'Downloading ' + v + (u.of ? ': ' + Math.floor((100 * u.got) / u.of) + '%' : '');
    else if (u.stage === 'ready') t = '<span class="news-dot" aria-hidden="true"></span>' + v + ' is downloaded and verified.' + (u.auto ? ' It installs the next time LARPSLOP opens, or now with Restart and update.' : '');
    else if (u.stage === 'available') t = v + ' is available.' + (u.cant === 'source' ? ' Update it with git.' : ' Download it from the release page.');
    else if (u.stage === 'checking') t = 'Checking for a new version';
    else if (u.stage === 'newest') t = 'Up to date' + (u.checked ? ', checked ' + inLine(atText(u.checked)) : '') + '.';
    else if (u.stage === 'error') t = '';
    else t = u.cant === 'source' ? '' : u.auto ? 'Checks for a new version each time LARPSLOP opens.' : 'Automatic updates are off.';
    if (u.unsigned) t += (t ? (/[.!?]$/.test(t) ? ' ' : '. ') : '') + esc(u.unsigned) + ' is on the releases page, but not signed with LARPSLOP’s key, so it isn’t installed.';
    const err = u.error ? snote('bad', (u.stage === 'error' ? 'Couldn’t update: ' : 'Not updated: ') + esc(u.error) + (/[.!?)]$/.test(u.error) ? '' : '.')) : '';
    return small(t) + err;
  }
  function updButton(s) {
    const u = s.update || {};
    if (u.cant === 'selftest' || u.cant === 'private') return '';
    if (u.applying) return sbtn('Updating', 'none', { ic: 'spin', spin: true, why: 'Installing the new version.', key: 'upd-act' });
    // (the newer version's notes beside it: the Release notes row is this version's)
    if (u.stage === 'ready') return sbtn('What’s new in ' + (u.version || ''), 'newNotes', { cls: 'quiet', ic: u.notes ? 'info' : 'ext', key: 'upd-news' }) +
      sbtn('Restart and update', 'update', { cls: 'light', key: 'upd-act', why: gameOn(s) ? 'Close the game first.' : busyWhy(s) });
    if (u.stage === 'available') return sbtn('What’s new in ' + (u.version || ''), 'updPage', { ic: 'ext', key: 'upd-act' });
    if (u.stage === 'checking' || u.stage === 'downloading') return sbtn(u.stage === 'checking' ? 'Checking' : 'Downloading', 'none', { ic: 'spin', spin: true, why: u.stage === 'checking' ? 'Checking for updates.' : 'Downloading the update.', key: 'upd-act' });
    return sbtn('Check now', 'updCheck', { ic: 'refresh', key: 'upd-act' });
  }

  // ---------------------------------------------------------------- Settings, Controls: the keyboard and the mouse
  //
  // The host keeps them in the game's own settings file (Controls.cs), the one the F10 menu's Controls and Keys pages
  // write. state.controls: the values as larp takes them, every action of both layouts with its keys and its default
  // ones (the contract's order), each key name as shown, whether the game runs (then nothing here changes: larp would
  // write over it), what went wrong, and a count of the host's reads. A setting goes as set{key: 'control', value:
  // {name: <the file's key>, value}}; "Reset all keys" as set{key: 'keysDefault', value: <layout>}.

  const RUNNING = 'The game is running: change these in its F10 menu.';
  const EASES = ['off', '100', '150', '200', '250', '300'];
  const TEASES = ['off', '200', '300', '400', '600', '800'];
  // (an ease saved in the file that isn't listed, named on the list's Custom line: buildPicker)
  const msNow = (v) => (/^\d+$/.test(v || '') ? v + NB + 'ms' : String(v || ''));
  // the button prompts' values in the settings file, and their names here
  const PROMPTS = [['auto', 'Automatic'], ['xbox', 'Xbox'], ['playstation', 'PlayStation'], ['keys', 'Keyboard']];
  // the vehicle camera's values in the settings file (vehicle_auto_center), and their names here
  const VCAM = [['auto', 'After mouse look'], ['off', 'Never'], ['on', 'Game’s own']];
  // A key by its Windows virtual key: KeyboardEvent.keyCode in WebView2, which follows the keyboard layout as the game's
  // GetAsyncKeyState does (the key labelled Z on a German keyboard is Z, A on a French one is A; Num 8 with Num Lock off
  // is Up, to the game too). VK: virtual key -> larp's key name; a key with no name goes as 0xNN, which larp takes.
  // SIDE: the left and right Shift, Ctrl and Alt by KeyboardEvent.code (keyCode has one code for both sides). Controls.cs
  // BrowserCodes: the build's self-check compares the two. Escape cancels a capture.
  const VK = (() => {
    const m = { 0x08: 'Backspace', 0x09: 'Tab', 0x0D: 'Enter', 0x14: 'CapsLock', 0x20: 'Space', 0x21: 'PageUp', 0x22: 'PageDown', 0x23: 'End', 0x24: 'Home',
                0x25: 'Left', 0x26: 'Up', 0x27: 'Right', 0x28: 'Down', 0x2D: 'Insert', 0x2E: 'Delete',
                0x6A: 'NumMultiply', 0x6B: 'NumAdd', 0x6D: 'NumSubtract', 0x6E: 'NumDecimal', 0x6F: 'NumDivide',
                0xBA: 'Semicolon', 0xBB: 'Equals', 0xBC: 'Comma', 0xBD: 'Minus', 0xBE: 'Period', 0xBF: 'Slash', 0xC0: 'Backquote',
                0xDB: 'LBracket', 0xDC: 'Backslash', 0xDD: 'RBracket', 0xDE: 'Quote', 0xE2: 'IntlBackslash' };
    for (let i = 0; i < 26; i++) m[0x41 + i] = String.fromCharCode(0x41 + i);
    for (let i = 0; i < 10; i++) { m[0x30 + i] = String(i); m[0x60 + i] = 'Num' + i; }
    for (let i = 1; i <= 12; i++) if (i !== 7 && i !== 9 && i !== 10) m[0x6F + i] = 'F' + i;
    return m;
  })();
  const SIDE = { ShiftLeft: 'Shift', ShiftRight: 'RShift', ControlLeft: 'Ctrl', ControlRight: 'RCtrl', AltLeft: 'Alt', AltRight: 'RAlt' };
  const hex2 = (vk) => (vk < 16 ? '0' : '') + vk.toString(16).toUpperCase();
  const MOUSE = ['LMB', 'MMB', 'RMB', 'Mouse4', 'Mouse5'];          // MouseEvent.button 0 to 4
  // the keys refused by virtual key, and why (NOT_TAKEN for the rest larp gets no use of)
  // (each says what to do next: the capture is still waiting for a key)
  const WINDOWS_KEY = 'The Windows key is Windows’ own. Press another key.';
  const REFUSED = { 0x76: 'F7 switches the first-person view in the game. Press another key.', 0x78: 'F9 shows LARPSLOP’s performance panel in the game. Press another key.',
                    0x79: 'F10 opens LARPSLOP’s menu in the game. Press another key.', 0x5B: WINDOWS_KEY, 0x5C: WINDOWS_KEY };
  const NOT_TAKEN = 'LARPSLOP can’t use that key. Press another key.';
  const IME = 'Your input method took that key. Turn it off and press the key again.';
  // The key's name in the settings file, or why it is refused ({why}). Not taken: an unknown key (0), the menu key, Print
  // Screen, Sleep, the browser, volume, media and app keys (Windows acts on them), and a character typed by another program.
  function keyOf(e) {
    const vk = e.keyCode | 0;
    if (vk === 229 || e.isComposing) return { why: IME };
    if (vk >= 0x10 && vk <= 0x12) {
      // (by KeyboardEvent.location when the code is unknown: 1 left, 2 right)
      const side = SIDE[e.code] || [['Shift', 'RShift'], ['Ctrl', 'RCtrl'], ['Alt', 'RAlt']][vk - 0x10][e.location - 1];
      return side ? { name: side } : { why: NOT_TAKEN };
    }
    if (REFUSED[vk]) return { why: REFUSED[vk] };
    if (VK[vk]) return { name: VK[vk] };
    if (vk < 0x08 || vk > 0xFE || vk === 0x2C || vk === 0x5D || vk === 0x5F || (vk >= 0xA6 && vk <= 0xB7) || vk === 0xE7) return { why: NOT_TAKEN };
    return { name: '0x' + hex2(vk) };
  }
  const ARROW = { Up: '↑', Down: '↓', Left: '←', Right: '→' };
  // the groups each layout's keys are listed in (in the contract's order within each)
  const STICK = /^pad_(ls_|rs_|up$|down$|left$|right$|l3$|r3$)/;
  const KGROUPS = {
    pc: [['On foot', (a) => a.mode === 'foot' || a.mode === 'aiming'], ['In a vehicle', (a) => a.mode === 'vehicle' || a.mode === 'driving'],
         ['In a plane or helicopter', (a) => a.mode === 'flying'], ['Map and pause menu', (a) => a.mode === 'map'],
         ['Shared controls', (a) => a.mode === 'both']],
    pad: [['Buttons', (a) => !STICK.test(a.id)], ['Sticks and D-pad', (a) => STICK.test(a.id)]],
  };

  // the controls of the state, with a change on its way to the host shown until the host has read the file again
  let capture = null;            // the action whose key is being changed: {id, note (why the last key was refused)}
  let pending = null;            // {id, keys, read}: a key just set, until the host's next read
  function ctl(s) {
    const c = Object.assign({ layout: 'pc', mouseLook: true, rawMouse: true, sensitivity: 1, invert: false, steeringEase: '200', throttleEase: 'off', prompts: 'auto', movingShadows: true, firstPerson: false, vehicleCamera: 'auto',
                              actions: [], shown: {}, running: false, mouseSwapped: false,
                              error: null, read: 0 },
                            (s && s.controls) || {});
    if (pending && pending.read !== c.read) pending = null;
    c.actions = c.actions.map((a) => (pending && a.id === pending.id ? Object.assign({}, a, { keys: pending.keys }) : a));
    return c;
  }
  // the game's settings file couldn't be read or written, in plain words and what to do; Windows' own words (e.detail)
  // in the line's tooltip
  function ctlError(e) {
    const inUse = /being used by another process|cannot access the file/i.test(e.detail || '');
    if (e.kind === 'read') return inUse ? 'Couldn’t read the game’s settings file: another program is using it, so the defaults are shown. Close the game, then open this tab again.'
      : 'Couldn’t read the game’s settings file, so the defaults are shown. Close the game, then open this tab again.';
    return inUse ? 'Couldn’t save: another program is using the game’s settings file. Close the game, then change it again.'
      : 'Couldn’t save the change to the game’s settings file. Close the game, then change it again.';
  }
  const keyName = (c, k) => c.shown[k] || k;
  const keysSaid = (c, keys) => (keys.length ? keys.map((k) => keyName(c, k)).join(', ') : 'no key');
  const sameKeys = (a, b) => a.length === b.length && a.every((k) => b.indexOf(k) >= 0);
  function chip(c, k) {
    const t = esc(keyName(c, k));
    return ARROW[k] ? '<kbd title="' + t + '"><span aria-hidden="true">' + ARROW[k] + '</span><span class="sr">' + t + '</span></kbd>' : '<kbd>' + t + '</kbd>';
  }
  // two actions one key presses at the same time: one layout, and modes that meet (on foot and aiming meet; vehicle meets
  // driving and flying, which never meet each other; both meets all)
  const onFoot = (a) => a.mode === 'foot' || a.mode === 'aiming';
  const meet = (a, b) => {
    if (a.layout !== b.layout) return false;
    if (a.mode === 'both' || b.mode === 'both' || a.mode === b.mode) return true;
    if (a.mode === 'map' || b.mode === 'map') return false;
    if (onFoot(a) || onFoot(b)) return onFoot(a) && onFoot(b);
    return a.mode === 'vehicle' || b.mode === 'vehicle';
  };

  // the keys of the layout: each action's label, its keys in a box that takes a new one, and a way back to its default
  function keysHTML(c, why) {
    const layout = c.layout === 'pad' ? 'pad' : 'pc';
    const list = c.actions.filter((a) => a.layout === layout);
    if (capture && !list.some((a) => a.id === capture.id)) capture = null;
    const off = why ? ' aria-disabled="true" title="' + esc(why) + '" aria-describedby="ctl-why"' : '';
    const row = (a) => {
      const cap = !!capture && capture.id === a.id;
      const also = list.filter((b) => b !== a && meet(a, b) && b.keys.some((k) => a.keys.indexOf(k) >= 0)).map((b) => esc(b.label));
      const keys = a.keys.length ? a.keys.map((k) => chip(c, k)).join('') : '<span class="knone">No key</span>';
      const back = keysSaid(c, a.def);
      const adding = cap && capture.add;
      // (the words the search looks in: the action's name and its keys' names)
      const words = (a.label + ' ' + a.keys.map((k) => keyName(c, k) + ' ' + k).join(' ')).toLowerCase();
      let h = '<div class="krow' + (cap ? ' is-cap' : '') + '" data-words="' + esc(words) + '"><span class="kl">' + esc(a.label) +
        (also.length ? '<small class="kc">' + icon('bang') + '<span>Same key as ' + joinAnd(also) + '</span></small>' : '') + '</span>' +
        '<button class="kb" type="button" data-act="capture" data-id="' + a.id + '" data-key="key-' + a.id + '" aria-label="' +
        esc(a.label + ': ' + (cap ? (adding ? 'press a key to add' : 'press the new key') : keysSaid(c, a.keys) + '. Change')) + '"' + (cap ? ' aria-describedby="khint"' : off) + '>' +
        (cap ? (adding ? keys : '') + '<span class="kwait">' + (adding ? 'and…' : 'Press a key…') + '</span>' : keys) + '</button><span class="kd">' +
        // (each in a column of its own, the same in every row: back to the default, no key, then another key)
        (!cap && !sameKeys(a.keys, a.def) ? '<button class="ib" type="button" data-act="keyDefault" data-id="' + a.id + '" data-key="keydef-' + a.id + '" aria-label="' +
          esc(a.label + ': back to ' + back) + '"' + (off || ' title="Back to ' + esc(back) + '"') + '>' + icon('undo') + '</button>' : '') +
        // (the action left with no key: a keyboard reaches it here, as the capture takes every key)
        (!cap && a.keys.length ? '<button class="ib" type="button" data-act="keyNone" data-id="' + a.id + '" data-key="keynone-' + a.id + '" aria-label="' +
          esc(a.label + ': remove ' + (a.keys.length > 1 ? 'its keys' : 'its key')) + '"' + (off || ' title="' + (a.keys.length > 1 ? 'Remove keys' : 'Remove key') + '"') + '>' +
          icon('x') + '</button>' : '') +
        // (another key for it, up to three: both work)
        (!cap && a.keys.length && a.keys.length < KEYS_MOST ? '<button class="ib" type="button" data-act="keyAdd" data-id="' + a.id + '" data-key="keyadd-' + a.id + '" aria-label="' +
          esc(a.label + ': add another key') + '"' + (off || ' title="Add another key"') + '>' + icon('plus') + '</button>' : '') + '</span></div>';
      if (cap) h += '<p class="khint" id="khint" role="status">' + (capture.note ? icon('bang') + '<span>' + esc(capture.note) + '</span>'
          : '<span>' + (adding ? 'The key pressed is added to ' + esc(keysSaid(c, a.keys)) + '. ' : '') + 'Press a key. For a mouse button or the wheel, click or scroll on this box. Esc cancels.</span>') +
        (a.keys.length ? '<button class="btn sm" type="button" data-act="keyNone" data-id="' + a.id + '" data-key="keynone-cap-' + a.id + '">' +
          (a.keys.length > 1 ? 'Remove keys' : 'Remove key') + '</button>' : '') + '</p>';
      return h;
    };
    const changed = list.some((a) => !sameKeys(a.keys, a.def));
    const sw = (c.actions.filter((a) => a.id === 'switch_mode')[0] || { keys: [] }).keys;
    const note = 'Choose an action below, then press the new key or mouse button.' +
      (layout === 'pc' && sw.length ? ' ' + sw.map((k) => keyName(c, k)).join(' or ') + ' switches between the keys on foot and in a vehicle.' : '');
    let h = srow('Keys', small(esc(note)), sbtn('Reset all keys', 'keysDefault', { cls: 'danger', why: why || (changed ? '' : 'Every key is at its default.') }), 'keys-h');
    // (the search: filters the rows by an action's name or a key's, in place: keyFilter)
    h += '<label class="ksearch">' + icon('search') + '<input type="search" data-in="ksearch" data-key="ksearch" placeholder="Find an action or a key" ' +
      'aria-label="Find an action or a key" autocomplete="off" spellcheck="false"></label>';
    h += '<div class="keys" id="keys">' + KGROUPS[layout].map((g, i) => {
      const rows = list.filter(g[1]);
      return '<section aria-labelledby="kg-' + i + '"><h4 id="kg-' + i + '">' + g[0] + '</h4>' + rows.map(row).join('') + '</section>';
    }).join('') + '<p class="knomatch" hidden>No action or key matches.</p>';
    const k = (x) => '<kbd>' + x + '</kbd>';
    h += '<p class="keys-also"><span>' + k('F7') + ' first-person view</span><span>' + k('F9') + ' performance panel</span><span>' + k('F10') + ' settings menu</span><span>' +
      k('Alt') + k('Enter') + ' full screen or window</span></p></div>';
    return h;
  }

  // a setting kept in the game's settings file
  const control = (name, value) => setting('control', { name: name, value: value });
  SEGS.kbLayout = (v) => { capture = null; control('keyboard_layout', v); };
  SEGS.ease = (v) => control('steering_ease', v);
  SEGS.tease = (v) => control('throttle_ease', v);
  SEGS.prompts = (v) => control('button_prompts', v);
  SEGS.vcam = (v) => control('vehicle_auto_center', v);

  // the pane drawn again (a capture began, ended or refused a key), the focus on the action's key box
  function redrawControls(focusId) {
    if (openId !== 'settings' || cat !== 'controls' || !S) return;
    renderSettings(DRAWERS.settings.body, S);
    const b = focusId && $('[data-key="key-' + focusId + '"]', DRAWERS.settings.body);
    if (b) b.focus();
  }
  function startCapture(id, add) {
    const c = ctl(S);
    if (c.running) return;
    capture = { id: id, note: '', add: !!add };
    redrawControls(id);
  }
  function endCapture(focus) {
    clearTimeout(ctrlTimer); ctrlTimer = 0;
    if (!capture) return;
    const id = capture.id;
    capture = null;
    redrawControls(focus ? id : null);
  }
  // the key taken: the action's only key from now on, or (Add another key) one more of its keys
  let swallowUp = '', swallowClick = false, ctrlTimer = 0;
  const KEYS_MOST = 3;
  function bind(name) {
    const id = capture.id, add = capture.add;
    clearTimeout(ctrlTimer); ctrlTimer = 0;
    capture = null;
    const a = ctl(S).actions.filter((x) => x.id === id)[0];
    let keys = [name];
    // (an F7 from before goes: the host takes no list with it, Controls.cs Checked)
    const kept = a ? a.keys.filter((k) => k !== 'F7') : [];
    if (add && a) keys = kept.indexOf(name) >= 0 ? kept : kept.concat([name]).slice(0, KEYS_MOST);
    pending = { id: id, keys: keys, read: ctl(S).read };
    control('key_' + id, keys.join(', '));
    redrawControls(id);
    say((a && a.label ? a.label + ': ' : '') + keysSaid(ctl(S), keys));
  }
  // "No key": the action has none (the file's `none`)
  function keyNone(el) {
    const id = el.dataset.id;
    clearTimeout(ctrlTimer); ctrlTimer = 0;
    capture = null;
    pending = { id: id, keys: [], read: ctl(S).read };
    control('key_' + id, 'none');
    redrawControls(id);
    say('No key');
  }
  // the search over the keys: a row shows when every word typed is in its action's name or its keys' names
  let kq = '';
  function keyFilter(root) {
    const box = $('#keys', root || document);
    if (!box) return;
    const words = kq.toLowerCase().split(/\s+/).filter(Boolean);
    let any = false;
    $$('section', box).forEach((sec) => {
      let shown = 0;
      $$('.krow', sec).forEach((r) => {
        const on = !words.length || r.classList.contains('is-cap') || words.every((w) => (r.dataset.words || '').indexOf(w) >= 0);
        r.hidden = !on;
        const hint = r.nextElementSibling;
        if (hint && hint.classList.contains('khint')) hint.hidden = !on;
        if (on) shown++;
      });
      sec.hidden = !shown;
      if (shown) any = true;
    });
    const none = $('.knomatch', box);
    if (none) none.hidden = any;
  }
  INPUTS.ksearch = (el) => { kq = el.value; keyFilter(); };
  function refuse(note) { clearTimeout(ctrlTimer); ctrlTimer = 0; capture.note = note; redrawControls(capture.id); }

  // While a capture is on, every key goes to it, before the page's own keys (the drawer's Esc and Tab, the radios'
  // arrows) and the browser's: the key's name is taken, Esc cancels, the rest is refused with why. A mouse button or a
  // wheel notch on the capturing box is taken too; a click anywhere else cancels (and does what it does).
  window.addEventListener('keydown', (e) => {
    if (!capture) return;
    // (a dialog that opened over the capture ends it, and the key goes to the dialog)
    if (!modal.hidden) { endCapture(false); return; }
    e.preventDefault();
    e.stopImmediatePropagation();
    if (e.repeat) return;
    if (e.code === 'Escape' || e.keyCode === 27) { clearTimeout(ctrlTimer); ctrlTimer = 0; endCapture(true); return; }
    // (AltGr comes as a left Ctrl then a right Alt, at once: a left Ctrl waits a moment for the right Alt)
    if (e.code === 'ControlLeft') { swallowUp = e.code; clearTimeout(ctrlTimer); ctrlTimer = setTimeout(() => { if (capture) bind('Ctrl'); }, 40); return; }
    const k = keyOf(e);
    if (k.name) { swallowUp = e.code; bind(k.name); return; }
    refuse(k.why);
  }, true);
  // (the key's release goes nowhere: a Space or Enter let go on the box would start a capture again)
  window.addEventListener('keyup', (e) => {
    if (!capture && e.code !== swallowUp) return;
    if (e.code === swallowUp) swallowUp = '';
    e.preventDefault();
    e.stopImmediatePropagation();
  }, true);
  window.addEventListener('mousedown', (e) => {
    swallowClick = false;
    if (!capture) return;
    const box = e.target.closest && e.target.closest('[data-act="capture"]');
    if (!box || box.dataset.id !== capture.id) return;
    e.preventDefault();
    e.stopImmediatePropagation();
    swallowClick = e.button === 0;              // (the click that follows is the binding's, not a new capture)
    // (with the buttons swapped in Windows, MouseEvent.button is the logical one and the game reads the physical one)
    const button = ctl(S).mouseSwapped && (e.button === 0 || e.button === 2) ? 2 - e.button : e.button;
    if (MOUSE[button]) bind(MOUSE[button]); else refuse(NOT_TAKEN);
  }, true);
  window.addEventListener('click', (e) => {
    if (swallowClick) { swallowClick = false; e.preventDefault(); e.stopImmediatePropagation(); return; }
    if (capture && !(e.target.closest && e.target.closest('.krow.is-cap'))) { capture = null; setTimeout(() => redrawControls(null), 0); }
  }, true);
  // (the side buttons go nowhere: no back or forward)
  window.addEventListener('mouseup', (e) => { if (e.button === 3 || e.button === 4) e.preventDefault(); }, true);
  window.addEventListener('wheel', (e) => {
    if (!capture || !e.deltaY) return;
    const box = e.target.closest && e.target.closest('[data-act="capture"]');
    if (!box || box.dataset.id !== capture.id) return;
    e.preventDefault();
    e.stopImmediatePropagation();
    bind(e.deltaY < 0 ? 'WheelUp' : 'WheelDown');
  }, { capture: true, passive: false });
  window.addEventListener('blur', () => endCapture(false));

  const keyCapture = (el) => { if (!capture || capture.id !== el.dataset.id) startCapture(el.dataset.id); };
  function keyDefault(el) {
    const a = ctl(S).actions.filter((x) => x.id === el.dataset.id)[0];
    if (!a) return;
    pending = { id: a.id, keys: a.def, read: ctl(S).read };
    control('key_' + a.id, 'default');
    redrawControls(a.id);
  }
  function keysDefault() {
    const pad = ctl(S).layout === 'pad';
    dialog({
      title: 'Reset all keys?', lead: 'Every key in the ' + (pad ? 'controller keys' : 'PC keys and mouse') + ' list goes back to its default.',
      yes: 'Reset all keys', no: 'Cancel', danger: true, onYes: () => setting('keysDefault', pad ? 'pad' : 'pc'),
    });
  }
  // a switch kept in the game's settings file (data-ctl: its key there)
  function ctlToggle(el) {
    const on = el.getAttribute('aria-checked') !== 'true';
    el.setAttribute('aria-checked', String(on));
    const st = el.previousElementSibling;
    if (st && st.classList.contains('state')) st.textContent = on ? 'On' : 'Off';
    control(el.dataset.ctl, on ? 'on' : 'off');
  }

  // look sensitivity: the slider's fill and its value with two decimals
  function rangeOut(r) {
    r.style.setProperty('--fill', ((r.value - r.min) / (r.max - r.min)) * 100 + '%');
    const dec = r.dataset.dec != null ? Number(r.dataset.dec) : 2;
    const t = Number(r.value) === 0 && r.dataset.zero ? r.dataset.zero : Number(r.value).toFixed(dec);
    r.setAttribute('aria-valuetext', t);
    const o = r.parentNode.querySelector('[data-out]');
    if (o) o.textContent = t;
  }
  // the picture's settings in the game's settings file: each segmented one, and the two sliders (written 250 ms after the last move)
  ['upscaler', 'upscaler_mode', 'frame_generation', 'frame_generator', 'texture_detail', 'motion_blur'].forEach((k) => { SEGS['pic-' + k] = (v) => control(k, v); });
  const sliders = { sharp: 'upscaler_sharpening', gamma: 'gamma', sens: 'mouse_sensitivity' };
  const edits = new Map();
  function commitSlider(key) {
    const edit = edits.get(key);
    if (!edit) return;
    clearTimeout(edit.timer);
    edits.delete(key);
    control(sliders[key], edit.value);
  }
  Object.keys(sliders).forEach((key) => {
    INPUTS[key] = (el) => {
      rangeOut(el);
      if (edits.has(key)) clearTimeout(edits.get(key).timer);
      const value = key === 'sharp' && Number(el.value) === 0 ? 'off' : el.value;
      edits.set(key, { value, raw: el.value, timer: setTimeout(() => commitSlider(key), 250) });
    };
    BLURS[key] = () => commitSlider(key);
  });
  document.addEventListener('change', (e) => commitSlider(e.target.dataset.in));
  // A slider held by the pointer, or a list whose choices are open, is never drawn again under it (the drag would stop
  // following, the list would close): the Settings pane waits for the release or the choice, then catches up with the
  // state. (An open list sends the page no pointer or key events: it lets go on its change, on losing the focus, or on
  // the next key or press in the page, after Esc closed it.)
  let held = null, heldBehind = false;
  const HELD = 'input[type="range"], .spane-in select';
  document.addEventListener('pointerdown', (e) => {
    const t = e.target.matches && e.target.matches(HELD) ? e.target : null;
    if (held && held !== t) letGo();
    held = t;
  }, true);
  function letGo() {
    if (!held) return;
    held = null;
    // (after the release's change event, so the move is on its way first)
    if (heldBehind) setTimeout(() => { heldBehind = false; if (openId === 'settings' && S) renderSettings(DRAWERS.settings.body, S); }, 0);
  }
  ['pointerup', 'pointercancel'].forEach((t) => document.addEventListener(t, () => { if (held && held.type === 'range') letGo(); }, true));
  ['change', 'focusout'].forEach((t) => document.addEventListener(t, (e) => { if (held && e.target === held && held.tagName === 'SELECT') letGo(); }));
  document.addEventListener('keydown', (e) => { if (held && held.tagName === 'SELECT' && e.key !== 'F4' && !(e.altKey && /^Arrow(Up|Down)$/.test(e.key))) letGo(); }, true);
  window.addEventListener('blur', letGo);
  // a slider's value from the state, unless it is being moved (focused, or a move not sent yet); one just drawn has no
  // value of its own yet and always takes one: the move on its way to the host, else the state's
  function fillSlider(el, key, v) {
    if (!el) return;
    const edit = edits.get(key);
    if (!el.__filled) { el.value = edit ? edit.raw : v; el.__filled = true; }
    else if (document.activeElement !== el && !edit) el.value = v;
    rangeOut(el);
  }

  // the values a player edits in place: set from the state only while they are not being edited
  let extraTimer = 0;
  function fillSettings(pane, s) {
    const set = s.settings || {};
    fillSlider($('[data-in="sens"]', pane), 'sens', ctl(s).sensitivity);
    const ks = $('[data-in="ksearch"]', pane);
    if (ks) { if (document.activeElement !== ks) ks.value = kq; keyFilter(pane); }
    // (the picture's sliders: the file's value, its default where it says none)
    const pic = ctl(s).picture || {}, sharp = pic.upscaler_sharpening, gam = pic.gamma;
    fillSlider($('[data-in="sharp"]', pane), 'sharp', !sharp || sharp === 'default' || sharp === 'off' ? 0 : sharp);
    fillSlider($('[data-in="gamma"]', pane), 'gamma', !gam || gam === 'default' ? 15 : gam);
    const box = $('[data-in="extra"]', pane);
    if (box) {
      if (document.activeElement !== box && !extraTimer) box.value = set.extra || '';
      const status = $('#manual-status', pane);
      const lines = (set.extra || '').split('\n').filter((line) => line.trim() && !line.trim().startsWith('#'));
      // (said only when there are some: the group's name says what it is)
      status.textContent = lines.length ? plural(lines.length, 'switch', 'switches') : '';
      const note = $('#extra-note', pane), t = s.extraNote || '';
      if (note.__t !== t) { note.__t = t; note.innerHTML = t ? icon('bang') + '<span>' + esc(t) + '</span>' : ''; note.hidden = !t; }
    }
  }

  INPUTS.extra = (el) => {
    clearTimeout(extraTimer);
    extraTimer = setTimeout(() => { extraTimer = 0; setting('extra', el.value); }, 600);
  };
  // "Add a switch": its line in the box (in place of a line of the same switch), saved at once
  INPUTS.insert = (el) => {
    const line = el.value, box = $('#set-extra');
    el.value = '';
    if (!line || !box) return;
    const name = line.slice(0, line.indexOf('=')).toUpperCase();
    const lines = box.value.split(/\r?\n/).filter((l, i, a) => l.trim() || i < a.length - 1);
    const same = (l) => l.includes('=') && l.split('=')[0].trim().toUpperCase() === name;
    const at = lines.findIndex(same);
    if (at >= 0) {
      lines[at] = line;
      for (let i = lines.length - 1; i > at; i--) if (same(lines[i])) lines.splice(i, 1);
    } else lines.push(line);
    box.value = lines.join('\n');
    clearTimeout(extraTimer); extraTimer = 0;
    setting('extra', box.value);
    box.focus();
  };
  BLURS.extra = (el) => {
    clearTimeout(extraTimer); extraTimer = 0;
    if (((S && S.settings && S.settings.extra) || '') !== el.value) setting('extra', el.value);
  };

  let catalog = null;
  function findSwitch() {
    const box = $('#set-extra');
    if (!box) return;
    const current = box.value.split('\n');
    const line = box.value.slice(0, box.selectionStart).split('\n').length - 1;
    const partial = /^LARP_\w*$/i.test(current[line].trim()) ? current[line].trim() : '';
    let matches = [], selected, value;
    function validate() {
      const text = value.value.trim();
      $('#dlg-yes').disabled = !selected || !text || (selected.reads === 'Set' && /^(0|off|no|false)$/i.test(text)) ||
        (selected.name === 'LARP_FRAME_RATE' && !/^([1-9]|[1-5]\d|60)$/.test(text));
    }
    function choose() {
      selected = matches[$('#switch-list').selectedIndex];
      const e = selected, details = $('#switch-info');
      const prev = e && current.find((l) => l.split('=')[0].trim().toUpperCase() === e.name && l.includes('='));
      details.textContent = !e ? (catalog ? 'No matching switches.' : 'Reading switches…') :
        e.text + ' Default: ' + e.def + '.' + (e.reads === 'Set' ? ' Any value enables this switch. Delete its line to turn it off.' : '') +
        (e.name === 'LARP_FRAME_RATE' ? ' Enter a whole number from 1 to 60.' : '');
      const warn = !e ? '' : ((e.rebuild ? 'Changing this switch rebuilds the shader cache at the next start. ' : '') +
        (e.tuned && S.settings.compatibilityMode ? 'Compatibility mode pauses this switch.' : '')).trim();
      $('#switch-warn').innerHTML = warn ? icon('bang') + '<span>' + esc(warn) + '</span>' : '';
      value.value = prev ? prev.slice(prev.indexOf('=') + 1).trim() : e && e.reads === 'Set' ? '1' : '';
      value.disabled = !e;
      $('#dlg-yes').textContent = prev ? 'Replace switch' : 'Add switch';
      validate();
    }
    function filter() {
      const q = $('#switch-q').value.trim().toLowerCase(), list = $('#switch-list');
      matches = (catalog || []).filter((e) => q.split(/\s+/).every((w) => (e.name + ' ' + e.text).toLowerCase().includes(w)));
      matches.sort((a, b) => Number(b.name.toLowerCase().includes(q)) - Number(a.name.toLowerCase().includes(q)) || a.name.localeCompare(b.name));
      list.innerHTML = matches.map((e) => '<option>' + esc(e.name) + '</option>').join('');
      list.selectedIndex = matches.length ? 0 : -1;
      choose();
    }
    dialog({ title: 'Find a switch', wide: true, no: 'Cancel', yes: 'Add switch', catalogReady: filter,
      body: '<label class="ksearch">' + icon('search') + '<input type="search" id="switch-q" placeholder="Search names and descriptions" aria-label="Search switches"></label>' +
        '<select class="switch-list" id="switch-list" size="5" aria-label="Matching switches"></select>' +
        '<p class="dlg-note" id="switch-info"></p><p class="snote is-warn" id="switch-warn"></p>' +
        '<label class="ksearch">Value<input id="switch-value" spellcheck="false" placeholder="Enter a value"></label>',
      onOpen: () => {
        value = $('#switch-value');
        value.oninput = validate;
        const q = $('#switch-q'), list = $('#switch-list');
        q.value = partial;
        q.oninput = filter;
        q.onkeydown = (e) => {
          if (e.key === 'ArrowDown') { e.preventDefault(); list.focus(); }
          if (e.key === 'Enter') { e.preventDefault(); value.focus(); }
        };
        list.onchange = choose;
        filter();
        if (!catalog) send('catalog');
      },
      onYes: () => {
        const extra = $('#set-extra');
        if (!extra || !selected) return;
        if (partial && current[line].trim() === partial) current.splice(line, 1);
        extra.value = current.join('\n');
        INPUTS.insert({ value: selected.name + '=' + value.value.trim() });
      },
    });
    $('#switch-q').focus();
  }

  // Paths in a collapsed section have no width until it opens. The groups open or closed are kept by id, the same in
  // every pane and after a search, until the launcher closes.
  const openGroups = new Map();
  document.addEventListener('toggle', (e) => {
    const d = e.target;
    if (d.matches('details.manual[open]')) fitPaths(d);
    if (d.id && d.matches('#d-settings details') && document.contains(d)) openGroups.set(d.id, d.open);
  }, true);

  // Search the same labels the player sees, including controls from the selected layout.
  const labels = '.srow .nm, .krow .kl, .manual summary';
  function settingsResults(s, query) {
    const words = query.toLowerCase().split(/\s+/), template = document.createElement('template');
    let html = '';
    for (const [id, name] of CATS) {
      template.innerHTML = PANES[id](s);
      $$(labels, template.content).forEach((node, i) => {
        // (the name alone: an action's label carries a small "also …" note of the actions its key shares)
        const bare = node.cloneNode(true);
        $$('small', bare).forEach((x) => x.remove());
        const title = bare.textContent.trim(), row = node.closest('.srow, .krow');
        const text = [name, title, row && row.dataset.words, row && ($('small', row) || {}).textContent].join(' ').toLowerCase();
        if (words.every((w) => text.includes(w))) html += '<button class="setting-hit" type="button" data-act="settingHit" data-id="' +
          id + '" data-index="' + i + '"><span>' + esc(title) + '</span><small>' + name + '</small></button>';
      });
    }
    return html || '<p class="dlg-note">No matching settings.</p>';
  }
  INPUTS.settingsSearch = () => {
    const body = DRAWERS.settings.body;
    renderSettings(body, S);
    $('.spane', body).scrollTop = 0;
  };

  // A native list keeps all choices one click away. The arrows skip unavailable values. A value saved that is none of
  // the choices (a hand-edited file) shows as Custom, so the row still has its list and its Tab stop.
  function buildPicker(group) {
    const radios = $$('[role="radio"]', group);
    let selected = radios.findIndex((b) => b.getAttribute('aria-checked') === 'true');
    const key = group.dataset.set || group.dataset.seg;
    const row = group.closest('.srow'), label = $('.nm', row).textContent;
    const list = document.createElement('select');
    list.dataset.key = 'pick-' + key;
    list.setAttribute('aria-label', label);
    if (selected === -1) {
      const own = new Option('Custom' + (group.dataset.now ? ' (' + group.dataset.now + ')' : ''), '');
      own.disabled = true;
      list.add(own);
    }
    radios.forEach((b) => {
      const item = new Option(b.textContent, b.dataset.value);
      item.disabled = b.getAttribute('aria-disabled') === 'true';
      item.title = b.title;
      list.add(item);
    });
    selected = selected === -1 ? 0 : selected + (list.options.length - radios.length);
    list.selectedIndex = selected;
    const available = Array.from(list.options).filter((item) => !item.disabled);
    list.disabled = !available.some((item) => item.index !== selected);
    list.title = list.options[selected].title;
    if (list.disabled) {
      const reason = radios.find((b) => b.getAttribute('aria-disabled') === 'true' && b.title);
      if (reason) group.title = list.title = reason.title;
    }
    // (what the choice made means, in the row's note, not only in a tooltip: a choice past the default only)
    const note = document.createElement('small');
    note.className = 'pick-note';
    note.id = 'pn-' + key;
    const sk = $('.sk', row);
    function showNote() {
      const o = list.selectedOptions[0], t = o && !o.disabled && !/^(default|auto|)$/.test(o.value) ? o.title : '';
      note.textContent = t;
      note.hidden = !t;
      if (t) list.setAttribute('aria-describedby', note.id); else list.removeAttribute('aria-describedby');
    }
    if (sk) { sk.appendChild(note); showNote(); }
    function commit() {
      list.title = list.selectedOptions[0].title;
      if (sk) showNote();
      applyChoice(group, list.value);
    }
    list.onchange = commit;
    // one step to the next or the previous choice that can be picked: the ‹ › buttons, and Left and Right
    list.__step = (delta) => {
      if (list.disabled) return;
      const index = list.selectedIndex;
      const next = delta > 0 ? available.find((item) => item.index > index) || available[0]
        : available.slice().reverse().find((item) => item.index < index) || available[available.length - 1];
      if (!next || next.index === index) return;
      list.selectedIndex = next.index;
      commit();
    };
    function arrow(delta) {
      const btn = document.createElement('button');
      btn.type = 'button';
      btn.tabIndex = -1;
      btn.disabled = list.disabled;
      btn.dataset.key = key + '-step-' + delta;
      btn.setAttribute('aria-label', (delta < 0 ? 'Previous ' : 'Next ') + label);
      btn.innerHTML = icon('chevR');
      btn.onclick = () => list.__step(delta);
      return btn;
    }
    group.className = 'picker';
    group.setAttribute('role', 'group');
    group.replaceChildren(arrow(-1), list, arrow(1));
  }

  // The keys on a Settings list (a picker's, or Quick picks'): a closed list on Windows takes a new value at every
  // arrow key or letter, and each is saved at once. Here Up and Down go to the row above or below, Left and Right step
  // a picker's choice, Enter, Space, Alt+Down and F4 open the list, and a choice is made only from the open list.
  function listKey(e, list) {
    const k = e.key;
    if (e.ctrlKey || e.metaKey) return false;
    // (Alt+Down and Alt+Up open the list: its own)
    if (e.altKey) { if (k === 'ArrowUp' || k === 'ArrowDown') held = list; return false; }
    if (k === 'F4') { held = list; return false; }
    if (k === 'ArrowLeft' || k === 'ArrowRight') { e.preventDefault(); if (list.__step) list.__step(k === 'ArrowRight' ? 1 : -1); return true; }
    if (k === 'ArrowUp' || k === 'ArrowDown') { e.preventDefault(); moveRow(list, k === 'ArrowDown' ? 1 : -1); return true; }
    if (k === 'Enter' || k === ' ') {
      e.preventDefault();
      held = list;
      try { list.showPicker(); } catch (x) { held = null; }
      return true;
    }
    if (k === 'Home' || k === 'End' || k === 'PageUp' || k === 'PageDown' || k.length === 1) { e.preventDefault(); return true; }
    return false;
  }
  // Up and Down in a Settings pane: from a row to the one above or below it, as in the game's own menus (the
  // first control of that row; the pane scrolls to it). Not in a text box, where they move the caret.
  const rowOf = (x) => x.closest('.srow, .krow, .reset-row, .ksearch, .ins, summary, .setting-hit') || x;
  function moveRow(from, dir) {
    const pane = from.closest('.spane-in');
    if (!pane) return false;
    const f = $$('button, summary, input, textarea, select, [tabindex="0"]', pane)
      .filter((x) => !x.disabled && x.tabIndex >= 0 && x.offsetParent !== null);
    let i = f.indexOf(from);
    if (i < 0) return false;
    const row = rowOf(from);
    while (i >= 0 && i < f.length && rowOf(f[i]) === row) i += dir;
    if (i < 0 || i >= f.length) return true;
    const to = rowOf(f[i]);
    while (dir < 0 && i > 0 && rowOf(f[i - 1]) === to) i--;
    f[i].focus({ preventScroll: true });
    f[i].scrollIntoView({ block: 'nearest' });
    return true;
  }

  function renderSettings(body, s) {
    if (!body.__built) {
      $('.dh h2', DRAWERS.settings.el).append($('#settings-title').content.cloneNode(true));
      // (the Saved line in the header, beside the search: in sight, and never over the pane or the window's edge)
      $('.dh-tools', DRAWERS.settings.el).innerHTML = '<p class="saved" role="status" aria-live="polite"></p><label class="ksearch settings-search">' + icon('search') +
        '<input type="search" data-in="settingsSearch" aria-label="Find a setting" aria-keyshortcuts="Control+F" placeholder="Find a setting (Ctrl+F)"></label>';
      // (the categories are tabs: one Tab stop, the arrow keys between them, the pane their panel)
      body.innerHTML = '<div class="sbody"><div class="snav" role="tablist" aria-label="Settings categories"></div><div class="spane" id="sp-pane" role="tabpanel" aria-labelledby="sp-h">' +
        '<h3 class="sr" id="sp-h"></h3><div class="spane-in"></div></div></div>';
      body.__built = true;
    }
    patch($('.snav', body), CATS.map((c) => '<button type="button" role="tab" id="tab-' + c[0] + '" data-act="cat" data-cat="' + c[0] + '" data-key="cat-' + c[0] +
      '" aria-selected="' + (c[0] === cat) + '" aria-controls="sp-pane"' + (c[0] === cat ? ' tabindex="0" data-autofocus' : ' tabindex="-1"') + '>' + c[1] + '</button>').join(''));
    $('#sp-h', body).textContent = CATS.filter((c) => c[0] === cat)[0][1];
    const pane = $('.spane-in', body);
    const query = $('[data-in="settingsSearch"]').value.trim();
    if (query) {
      $('#sp-h', body).textContent = 'Search results';
      patch(pane, settingsResults(s, query));
      return;
    }
    if (held && pane.contains(held)) { heldBehind = true; return; }
    // (the groups as they are now, before the pane is drawn again: a group opened by code a moment ago, whose toggle
    // event hasn't come yet, stays open)
    $$('details[id]', pane).forEach((d) => openGroups.set(d.id, d.open));
    const editor = $('#set-extra', pane);
    const editing = editor && (editor === document.activeElement || extraTimer);
    // (a slider with the focus keeps what it shows: taking it out of the page sends its move, before the state has it)
    const a = document.activeElement, slid = a && a.type === 'range' && pane.contains(a) ? [a.dataset.key, a.value] : null;
    const reset = RESET[cat] ? resetButton(cat, s) : '';
    const body0 = PANES[cat](s) + reset, why = paneWhy(s, body0);
    const html = (s.settingsError ? snote('bad', esc(s.settingsError)) : '') +
      (why ? snote('info', esc(why), ' id="pane-why"', 'swhy') : '') + body0;
    patch(pane, html, () => {
      $$('.seg', pane).forEach(buildPicker);
      // (a row none of whose controls can be changed now looks like every other such row: its name, value and control
      // dimmed together)
      $$('.srow', pane).forEach((row) => {
        const c = $$('.tog, .picker select, .range input', row);
        if (c.length && c.every((x) => x.disabled || x.getAttribute('aria-disabled') === 'true')) row.classList.add('is-off');
      });
      // (each control the line at the top explains: a screen reader hears its reason with it)
      if (why) $$('[aria-disabled="true"], select:disabled, input:disabled', pane).forEach((x) => {
        const d = x.getAttribute('aria-describedby') || '';
        if (!/\b(pane-why|ctl-why)\b/.test(d)) x.setAttribute('aria-describedby', (d + ' pane-why').trim());
      });
      // Reopen the group before patch restores focus to the changed control inside it.
      $$('details', pane).forEach((d) => {
        d.open = openGroups.has(d.id) ? openGroups.get(d.id) : d.id === 'manual-options' && !!((s.settings || {}).extra || '').trim();
      });
      // A cache measurement can refresh Advanced while an override is being typed.
      const box = editing && $('#set-extra', pane);
      if (box) {
        box.value = editor.value;
        box.setSelectionRange(editor.selectionStart, editor.selectionEnd);
      }
      const r = slid && $('[data-key="' + slid[0] + '"]', pane);
      if (r) { r.value = slid[1]; r.__filled = true; }
      requestAnimationFrame(() => fitPaths(pane));
    });
    fillSettings(pane, s);
  }
  function showCat(id, focus) {
    if (!PANES[id]) return;
    const d = DRAWERS.settings;
    const search = $('[data-in="settingsSearch"]');
    if (id !== cat || (search && search.value)) {
      if (search) search.value = '';
      capture = null;
      cat = id;
      if (S) renderSettings(d.body, S);
      $('.spane', d.body).scrollTop = 0;
      if (id === 'controls' || id === 'display') send('controlsRead');
    }
    if (focus) { const b = $('[data-cat="' + id + '"]', d.body); if (b) b.focus(); }
  }

  drawer('settings', {
    title: 'Settings',
    tools: true,
    open: function (opts, s) {
      if (opts.cat && PANES[opts.cat]) cat = opts.cat;
      if (s && !s.busy) send('sizes');     // (the caches' sizes, measured off the window's thread)
      if (cat === 'controls' || cat === 'display') send('controlsRead');
    },
    close: () => {
      capture = null;
      const search = $('[data-in="settingsSearch"]');
      if (search) search.value = '';
      Object.keys(sliders).forEach(commitSlider);
    },
    render: renderSettings,
    keydown: function (e) {
      const q = $('[data-in="settingsSearch"]');
      if (e.ctrlKey && shortcutKey(e) === 'f') { e.preventDefault(); q.focus(); q.select(); return true; }
      if (e.key === 'Escape' && q.value) { e.preventDefault(); q.value = ''; INPUTS.settingsSearch(); q.focus(); return true; }
      if (e.target === q && e.key === 'Enter') { e.preventDefault(); const hit = $('.setting-hit'); if (hit) hit.click(); return true; }
      // (a list: its keys never change the value by themselves; listKey)
      const list = e.target.closest && e.target.closest('.spane-in :is(.picker, .ins) select');
      if (list) return listKey(e, list);
      // (Up and Down from any other control of the pane but a text box: to the row above or below, as on a list; a
      // slider's own keys for its value are Left and Right)
      if ((e.key === 'ArrowUp' || e.key === 'ArrowDown') && !e.altKey && !e.ctrlKey && !e.metaKey && !e.shiftKey &&
          e.target.closest && e.target.closest('.spane-in') && !e.target.matches('textarea, input:not([type="range"])')) {
        e.preventDefault();
        moveRow(e.target, e.key === 'ArrowDown' ? 1 : -1);
        return true;
      }
      const b = e.target.closest && e.target.closest('.snav button');
      if (!b) return false;
      const ids = CATS.map((c) => c[0]), i = ids.indexOf(b.dataset.cat);
      const j = e.key === 'ArrowRight' || e.key === 'ArrowDown' ? i + 1 :
        e.key === 'ArrowLeft' || e.key === 'ArrowUp' ? i - 1 : e.key === 'Home' ? 0 : e.key === 'End' ? ids.length - 1 : null;
      if (j == null) return false;
      e.preventDefault();
      showCat(ids[(j + ids.length) % ids.length], true);
      return true;
    },
  });

  // ---------------------------------------------------------------- the Log

  let ROW = 20;                            // px per line: 20 times the Text size (app.css --ln-h; applyTextSize)
  const L = { id: null, auto: true, lines: [], lv: [], counts: [0, 0, 0], filter: 'all', rows: [], q: '', hits: [], hit: -1,
              follow: true, maxLen: 0, unseen: 0, loaded: false, charW: 7.6, foot: '' };
  // (larp's own fatal lines carry no level: its crash reports, a host GPU failure, the commit limit, main's Error:)
  const reWarn = /\b(WARN|WARNING)\b|\bwarning:/,
        reErr = /\b(ERROR|FATAL)\b|\berror:|panicked at|\bpanic\b|\blarp: (?:unhandled exception|host GPU failure|Windows commit limit)|^\s*Error: /;
  const level = (t) => (reErr.test(t) ? 2 : reWarn.test(t) ? 1 : 0);
  const passes = (i) => L.filter === 'all' || (L.filter === 'warn' ? L.lv[i] >= 1 : L.lv[i] === 2);

  // how a session ended, in a few words; why, shorter than the home screen says it
  const HOW = table({ running: 'playing now', closed: 'closed normally', stopped: 'you stopped it', crashed: 'ended with an error',
                      failed: 'didn’t start', backup: 'didn’t start, the automatic backup failed', unknown: 'end not recorded' });
  const CAUSE_SHORT = table({
    'cpu': 'processor lacks instructions', 'vcrt': 'Visual C++ runtime missing', 'os': 'Windows too old', 'gpu-removed': 'graphics card stopped',
    'commit': 'Windows ran out of memory', 'version': 'a different game version', 'files': 'shader files missing or unreadable', 'driver': 'graphics driver crashed',
    'title': 'the game’s code crashed', 'self': 'a bug in larp.exe', 'panic': 'a bug in larp.exe', 'abort': 'an internal error',
    'error': 'stopped on an error', 'oldgpu': 'card lacks a DirectX 12 feature', 'nodevice': 'DirectX 12 didn’t start', 'nomesh': 'card lacks mesh shaders',
  });
  function sessionById(id) { return ((S && S.sessions) || []).filter((x) => x.id === id)[0] || null; }
  // how it ended, or for the one running, what the game does now (the same words as the drawer's own status)
  function howText(x) {
    if (x.how !== 'running') return HOW[x.how] || x.how || '';
    const b = S && S.busy, st = b && b.stage;
    return st === 'compiling' || (st === 'running' && b.compile) ? 'preparing graphics' : st === 'starting' ? 'starting' : 'playing now';
  }
  const isLive = (x) => !!x && x.how === 'running';
  // (a running one in whole minutes gone, as its clock shows them: 41:31 is 41 min)
  const sesLen = (x) => (x.how === 'running' ? Math.floor(since(x.start) / 60) + NB + 'min' : x.seconds != null ? mins(x.seconds) : '');
  function sesMark(x) {
    if (isLive(x)) return 'is-live';
    if (x.how === 'closed' || x.how === 'stopped') return 'is-ok';
    if (x.how === 'crashed' || x.how === 'failed') return 'is-bad';
    return 'is-none';
  }
  function sessionCause(x) {
    const c = x.cause, det = [];
    let say;
    if (x.how === 'failed' && !c) say = 'The game didn’t start.';
    else if (c && c.id === 'error') say = 'larp.exe stopped: ' + String(c.line || 'an error').replace(/^\s*Error:\s*/i, '');
    else if (c && CAUSE[c.id]) say = CAUSE[c.id];
    else say = 'The game stopped with an error.';
    if (c && c.id === 'gpu-removed' && c.reason) det.push(c.reason + (REMOVED[c.reason] ? ', ' + REMOVED[c.reason] : ''));
    else if (c && c.module && c.id !== 'title') det.push('in ' + c.module);
    if (c && c.where) det.push('Card was in: ' + c.where);
    if (!c && x.code && x.code !== '0') det.push(codeText(x.code));
    return { say: say, det: det, vcrt: !!(c && c.id === 'vcrt'), clamp: !!(c && c.id === 'error') };
  }

  // The session the Log shows by itself: the running one, else the last.
  function autoId(s) {
    if (s.runningLog) return s.runningLog;
    if (s.lastSession && s.lastSession.log) return s.lastSession.log;
    // (no session yet: the launcher's own log, not an empty page)
    const first = (s.sessions || [])[0];
    return first ? first.id : LAUNCHER_LOG;
  }

  function sessHTML(s) {
    // newest first; nothing when there is none: the header says so
    const at = (x) => { const t = Date.parse(x.start); return isNaN(t) ? 0 : t; };
    const list = (s.sessions || []).slice().sort((a, b) => at(b) - at(a));
    // (the launcher's own log last, under the sessions)
    const own = '<li class="ses ses-own" role="option" data-act="logPick" data-id="' + LAUNCHER_LOG + '" data-key="ses-own" aria-selected="' + (L.id === LAUNCHER_LOG) +
      '" tabindex="' + (L.id === LAUNCHER_LOG ? 0 : -1) + '"><span class="d is-none"></span><span class="t">Launcher log</span><span class="m">LARPSLOP’s own</span></li>';
    if (!list.length) return own;
    return list.map((x, i) => {
      const sel = x.id === L.id;
      let ex = '', bad = false;
      const t = whenText(x.start);
      const m = [sesLen(x), howText(x)].filter(Boolean).map(esc).join(SEP);
      if (x.cause && CAUSE_SHORT[x.cause.id]) { ex = CAUSE_SHORT[x.cause.id]; bad = true; }
      else if (x.stats) ex = fps(x.stats.fpsAvg) + NB + 'fps on average';
      return '<li class="ses" role="option" data-act="logPick" data-id="' + esc(x.id) + '" data-key="ses-' + esc(x.id) + '" aria-selected="' + sel + '" tabindex="' +
        (sel || (!L.id && i === 0) ? 0 : -1) + '"><span class="d ' + sesMark(x) + '"></span><span class="t">' + esc(t) + '</span><span class="m">' + m + '</span>' +
        (ex ? '<span class="x' + (bad ? ' is-bad' : '') + '">' + esc(ex) + '</span>' : '') + '</li>';
    }).join('') + own;
  }
  const LAUNCHER_LOG = 'launcher.log';

  function logHeadHTML() {
    const x = sessionById(L.id);
    const acts = '<div class="lh-act">' +
      '<button class="btn sm" type="button" data-act="logCopy" data-key="logCopy"' + (L.rows.length ? '' : ' aria-disabled="true" title="No lines are shown."') + '>' + icon('copy') + '<span>Copy lines</span></button>' +
      (L.id === LAUNCHER_LOG ? '' : '<button class="btn sm" type="button" data-act="copySummary" data-key="logSummary" data-id="' + esc(L.id || '') + '"' +
        (L.id ? ' title="A short summary of this session for a bug report, with your user name and folders removed"' : ' aria-disabled="true" title="There is no log yet."') + '>' +
        icon('sum') + '<span>Copy summary</span></button>') +
      '<button class="btn sm" type="button" data-act="export" data-key="logExport" data-id="' + esc(L.id || '') + '"' + (L.id ? '' : ' aria-disabled="true" title="There is no log yet."') + '>' + icon('up') + 'Export…</button></div>';
    if (!L.id) return '<div class="lh-top"><h3 id="lh-t">No sessions yet</h3></div>';
    let title = L.id === LAUNCHER_LOG ? 'Launcher log' : 'Log';
    const meta = [];
    let fig = '', cause = '', ran = '';
    if (L.id === LAUNCHER_LOG) meta.push('Updates, system information and game starts');
    if (x) {
      title = whenText(x.start);
      const len = sesLen(x);
      if (len) meta.push(len);
      meta.push(howText(x));
      if (x.dred) meta.push('crash data on');
      ran = runHTML(x);
      if (x.stats) {
        const st = x.stats, ms = (v) => '<span class="n">' + (Math.round(v * 10) / 10).toFixed(1) + NB + 'ms</span>';
        // the pacing: the frame times' median and 99th percentile (larp measures them in 5 s windows: the median window's,
        // not percentiles over the whole session), the longest gap in the session, draws dropped for a pipeline not made yet
        const pace = [];
        if (st.median != null) pace.push('usual frame ' + ms(st.median));
        if (st.p99 != null) pace.push('slowest 1%' + NB + ms(st.p99));
        if (st.longest != null) pace.push('longest ' + ms(st.longest));
        // (larp says it once every 5 s, for the second before: a share of those samples, not of the whole session)
        if (st.droppedPct) pace.push('objects late in <span class="n">' + Math.round(st.droppedPct) + '%</span> of samples');
        const mem = cardMemText(st);
        // (the frame rate the one large figure: what a reader of a session looks for first)
        fig = '<p class="lh-fig lh-fps"><span class="big">' + fps(st.fpsAvg) + NB + 'fps</span> on average' + SEP + '<span class="n">' + Math.round(st.atCapPct) + '%</span> of the time at the ' +
          (st.cap || 30) + NB + 'fps cap</p>' + (pace.length ? '<p class="lh-fig lh-pace" title="' + esc(WINDOWS_NOTE) + '">Frame times: ' + pace.join(SEP) +
          // (what the windows mean, for a keyboard too: a button that shows the note under the line)
          '<button class="ib lh-q" type="button" data-act="paceNote" data-key="pace-note" aria-expanded="' + paceOpen + '" aria-controls="pace-note" ' +
          'aria-label="How frame times are measured">' + icon('info') + '</button></p>' +
          '<p class="lh-fig lh-note" id="pace-note"' + (paceOpen ? '' : ' hidden') + '>' + esc(WINDOWS_NOTE) + '</p>' : '') +
          (mem ? '<p class="lh-fig lh-pace">' + esc(mem) + '</p>' : '');
      }
      if (x.cause || x.how === 'crashed' || x.how === 'failed') {
        const w = sessionCause(x);
        cause = '<div class="cause sm">' + icon('x') + '<p class="say' + (w.clamp ? ' clamp' : '') + '"><b>' + esc(w.say) + '</b>' +
          (w.vcrt ? '<button class="btn sm" type="button" data-act="vcredist" data-key="vcredist">' + icon('ext') + 'Get it</button>' : '') + '</p>' +
          (w.det.length ? '<p class="det">' + w.det.map(esc).join(SEP) + '</p>' : '') +
          '<p class="cause-more"><button class="btn sm quiet" type="button" data-act="crashDetails" data-key="log-crash-details" data-id="' + esc(x.id) + '">' +
          icon('chevR') + '<span>What happened and what to try</span></button></p></div>';
      }
    }
    // the title and the buttons on one row; under it, full width, the cause first (what a crashed session's reader came
    // for), then what it ran with and its figures. In a short window that part scrolls and the lines keep their room.
    return '<div class="lh-top"><h3 id="lh-t">' + esc(title) + '</h3>' + acts + '</div>' +
      '<div class="lh-more"><p class="lh-meta">' + meta.filter(Boolean).map(esc).join(SEP) + '</p>' + cause + ran + fig + '</div>';
  }

  let paceOpen = false;
  // the header redrawn; the same session's header keeps where its lower part was scrolled to
  function logHead(box) {
    const head = $('.lhead', box), more = $('.lh-more', head), top = more && head.__id === L.id ? more.scrollTop : 0;
    head.__id = L.id;
    patch(head, logHeadHTML(), () => { const m = $('.lh-more', head); if (m && top) m.scrollTop = top; });
  }

  // larp's frame times come in 5 s windows (one line each): a session's median and 99th percentile are the median of
  // the windows' own, a typical window's figures; the longest is the session's
  const WINDOWS_NOTE = 'Frame times are measured in 5-second windows. The usual frame and the slowest 1% come from a typical window. ' +
    'The longest frame is the longest in the whole session. Objects come late while their shaders are still being prepared. That is checked once every 5 seconds.';
  const CONSOLE_NAME = table({ 'series-x': 'Series X', 'series-s': 'Series S' });

  // What a session ran with, under its title: its LARPSLOP and game versions (x.run, from its log's first lines; a log
  // from a launcher that did not record the game's version says so)
  function runHTML(x) {
    const r = x && x.run;
    if (!r) return '';
    const bits = [];
    if (r.launcher) bits.push('LARPSLOP ' + r.launcher);
    bits.push(r.recorded ? (r.game ? 'game ' + r.game : 'game version unknown') : 'game version not recorded');
    if (r.console) bits.push(CONSOLE_NAME[r.console] || r.console);
    if (x.fsr) bits.push('Upscaler ' + x.fsr);
    if (x.generator) bits.push('Frame generator ' + x.generator);
    if (x.rates) bits.push('Last sample ' + x.rates);
    return '<p class="lh-fig lh-pace lh-run">' + bits.map(esc).join(SEP) + '</p>';
  }

  // ---------------------------------------------------------------- comparing sessions
  // Two to four logged sessions side by side: how each went (its end line's figures, x.stats) and what each ran with
  // (x.run: the launcher's switches, and from launchers that record them the game's version and settings). A log that
  // does not have something says "not recorded"; nothing of today's settings stands in for it.
  const CMP_MOST = 4;
  let cmpIds = [], cmpEvery = false;
  const cmpAt = (x) => { const t = Date.parse(x.start); return isNaN(t) ? 0 : t; };
  const cmpSessions = () => ((S && S.sessions) || []).filter((x) => x.kind === 'game' && x.how !== 'running').sort((a, b) => cmpAt(b) - cmpAt(a));

  function logCompare() {
    const list = cmpSessions(), ids = list.map((x) => x.id);
    if (list.length < 2) { footSay('Comparing needs two finished game sessions.', 4000); return; }
    cmpIds = cmpIds.filter((id) => ids.indexOf(id) >= 0);
    if (cmpIds.length < 2) {
      // the session on show and the one before it (else the two newest)
      const i = Math.max(0, ids.indexOf(L.id)), j = i + 1 < ids.length ? i + 1 : i - 1;
      cmpIds = [ids[i], ids[j]];
    }
    dialog({
      title: 'Compare sessions',
      lead: 'Pick two to four sessions. Each column shows a session’s figures and settings, and the change from the oldest one.',
      body: '<div class="cmp-pick" role="group" aria-label="Sessions to compare">' + cmpPickHTML(list) + '</div><div class="cmp-out">' + cmpTableHTML() + '</div>',
      wide: true, cmp: true, no: 'Close',
    });
  }

  function cmpPickHTML(list) {
    return list.map((x) => {
      const on = cmpIds.indexOf(x.id) >= 0, full = !on && cmpIds.length >= CMP_MOST;
      return '<button type="button" class="cmp-ses" role="checkbox" aria-checked="' + on + '" data-act="cmpPick" data-id="' + esc(x.id) + '" data-key="cmp-' + esc(x.id) + '"' +
        (full ? ' aria-disabled="true" title="Four at most. Take one off first."' : '') + '><span class="d ' + sesMark(x) + '"></span><b>' + esc(whenText(x.start)) + '</b><small>' +
        [sesLen(x), HOW[x.how] || x.how || ''].filter(Boolean).map(esc).join(SEP) + '</small></button>';
    }).join('');
  }

  function cmpRedraw() {
    const body = $('#dlg-body'), pickEl = body && $('.cmp-pick', body), out = body && $('.cmp-out', body);
    if (!pickEl || !out) return;
    patch(pickEl, cmpPickHTML(cmpSessions()));
    patch(out, cmpTableHTML());
  }

  // "NAME=value" switches as a map (a run without its header: null)
  function cmpSwitches(x) {
    const r = x.run;
    if (!r || !r.switches) return null;
    const m = table({});
    r.switches.forEach((s) => { const i = String(s).indexOf('='); if (i > 0) m[s.slice(0, i)] = s.slice(i + 1); else m[s] = ''; });
    return m;
  }

  function cmpTableHTML() {
    const xs = cmpIds.map(sessionById).filter((x) => x && x.how !== 'running').sort((a, b) => cmpAt(a) - cmpAt(b));
    if (xs.length < 2) return '<p class="dlg-note">Pick ' + (xs.length ? 'one more session' : 'two sessions') + ' to compare.</p>';
    const round = (v, d) => { const f = Math.pow(10, d); return Math.round(v * f) / f; };
    const noFig = '<td class="na" title="No figures: under 30 s of play, or none could be read from its log">—</td>';
    // a figure: each session's, and its change from the first (oldest) column, marked better or worse (`up`: higher is better)
    const metric = (label, get, unit, d, up, note) => {
      const vals = xs.map((x) => { const v = x.stats ? get(x.stats) : null; return v == null || isNaN(v) ? null : v; });
      if (vals.every((v) => v == null)) return '';
      const cells = vals.map((v, i) => {
        if (v == null) return xs[i].stats ? '<td class="na">not measured</td>' : noFig;
        let delta = '';
        if (i > 0 && vals[0] != null) {
          const dv = round(v - vals[0], d);
          if (dv !== 0) delta = ' <small class="cmp-d ' + ((dv > 0) === up ? 'is-better' : 'is-worse') + '">' + (dv > 0 ? '+' : '−') + Math.abs(dv).toFixed(d) + '</small>';
        }
        return '<td><span class="n">' + round(v, d).toFixed(d) + (unit ? (unit === '%' ? '' : NB) + unit : '') + '</span>' + delta + '</td>';
      });
      return '<tr><th scope="row"' + (note ? ' title="' + esc(note) + '"' : '') + '>' + esc(label) + '</th>' + cells.join('') + '</tr>';
    };
    // a text: each session's (null: `missing`), the row marked where they differ
    const text = (label, get, missing) => {
      const vals = xs.map(get), diff = vals.some((v) => v !== vals[0]);
      return { diff: diff, html: '<tr' + (diff ? ' class="is-diff"' : '') + '><th scope="row">' + esc(label) + '</th>' +
        vals.map((v) => (v == null ? '<td class="na">' + esc(missing || 'not recorded') + '</td>' : '<td>' + esc(v) + '</td>')).join('') + '</tr>' };
    };
    const head = '<tr><td></td>' + xs.map((x) => '<th scope="col">' + esc(whenText(x.start)) + '<small>' + esc(sesLen(x)) + '</small></th>').join('') + '</tr>';
    const sect = (t) => '<tr class="cmp-sec"><th scope="rowgroup" colspan="' + (xs.length + 1) + '">' + esc(t) + '</th></tr>';

    // how each went
    const went = [
      text('Ended', (x) => (HOW[x.how] || x.how || '') + (x.cause && CAUSE_SHORT[x.cause.id] ? ': ' + CAUSE_SHORT[x.cause.id] : '')).html,
      metric('Average', (s) => s.fpsAvg, 'fps', 1, true),
      metric('Time at its fps cap', (s) => s.atCapPct, '%', 0, true),
      metric('Usual frame', (s) => s.median, 'ms', 1, false, WINDOWS_NOTE),
      metric('Slowest 1%', (s) => s.p99, 'ms', 1, false, WINDOWS_NOTE),
      metric('Longest frame', (s) => s.longest, 'ms', 1, false, 'The longest time between two frames in the whole session.'),
      metric('Samples with objects late', (s) => s.droppedPct, '%', 1, false, 'Late objects are counted for one second in every five. This is the share of those samples that had any.'),
      metric('Video memory, most in use', (s) => (s.cardMbPeak == null ? null : s.cardMbPeak / 1024), 'GB', 1, false),
      text('Video memory over budget', (x) => {
        const s = x.stats;
        if (!s) return '—';
        if (s.cardSamples > 0) return s.cardOverSamples > 0 ? 'up to ' + memSize(s.cardOverMb || 0) + ', in ' + s.cardOverSamples + ' of ' + plural(s.cardSamples, 'sample', 'samples')
                                                            : 'never (' + plural(s.cardSamples, 'sample', 'samples') + ')';
        return null;
      }).html,
      metric('Shared memory, most in use', (s) => (s.sharedMbPeak == null ? null : s.sharedMbPeak / 1024), 'GB', 1, false),
    ].filter(Boolean);

    // what each ran with: the differences (every row with "Show every setting")
    const ran = [];
    const add = (row) => { if (cmpEvery || row.diff) ran.push(row.html); };
    const rec = (x) => !!(x.run && x.run.recorded);
    add(text('LARPSLOP', (x) => (x.run && x.run.launcher) || null));
    add(text('Game version', (x) => (rec(x) ? x.run.game || 'unknown' : null)));
    add(text('Console', (x) => (x.run && x.run.console ? CONSOLE_NAME[x.run.console] || x.run.console : null)));
    if (xs.some((x) => x.fsr)) add(text('FSR upscaler loaded', (x) => x.fsr || null));
    if (xs.some((x) => x.generator)) add(text('Frame generator', (x) => x.generator || null));
    if (xs.some((x) => x.rates)) add(text('Last frame sample', (x) => x.rates || null));
    add(text('Graphics card', (x) => (x.stats && x.stats.card) || null, 'not known'));
    add(text('Crash data', (x) => (x.dred ? 'on' : 'off')));
    const sw = xs.map(cmpSwitches), names = {};
    sw.forEach((m) => { if (m) Object.keys(m).forEach((k) => { names[k] = 1; }); });
    Object.keys(names).sort().forEach((k) => add(text(k, (x, i) => { const m = sw[i]; return !m ? null : k in m ? m[k] || 'on' : 'not set'; })));
    const keys = {};
    xs.forEach((x) => { if (rec(x)) ['picture', 'controls'].forEach((g) => Object.keys(x.run[g] || {}).forEach((k) => { keys[k] = 1; })); });
    Object.keys(keys).sort().forEach((k) => add(text(k, (x) => {
      if (!rec(x)) return null;
      const v = (x.run.picture || {})[k] != null ? x.run.picture[k] : (x.run.controls || {})[k];
      return v != null ? String(v) : 'default';
    })));
    add(text('Keys changed', (x) => (rec(x) ? String(x.run.keys || 0) : null)));
    const older = xs.some((x) => !rec(x));

    const toggle = '<button class="btn sm quiet" type="button" data-act="cmpEvery" data-key="cmpEvery" aria-pressed="' + cmpEvery + '">' +
      (cmpEvery ? 'Show the differences only' : 'Show every setting') + '</button>';
    const settings = ran.length ? ran.join('') : '<tr><td class="na" colspan="' + (xs.length + 1) + '">The same switches and settings in all of them.</td></tr>';
    return '<div class="cmp-wrap"><table class="cmp"><thead>' + head + '</thead><tbody>' + sect('How it went') + went.join('') + sect('What it ran with') + settings +
      '</tbody></table></div><div class="cmp-foot">' + toggle +
      (older ? '<p class="dlg-note">Sessions from older launchers didn’t record the game’s version or settings, so they show “not recorded”.</p>' : '') + '</div>';
  }

  function logSkeleton() {
    const radio = (v, label, on) => '<button type="button" role="radio" data-value="' + v + '" aria-checked="' + on + '" tabindex="' + (on ? 0 : -1) + '">' + label + '<span class="ct" data-ct="' + v + '"></span></button>';
    return '<div class="lbody">' +
      '<div class="lside"><h3 class="lside-h" id="ls-h">Sessions</h3><ul class="sess" role="listbox" aria-labelledby="ls-h"></ul>' +
        '<p class="sess-empty" hidden>A log appears here each time you play.</p>' +
        '<button class="btn sm quiet" type="button" data-act="logCompare" data-key="log-compare" title="Two to four sessions side by side: their figures and what each ran with">' +
          icon('cmp') + 'Compare sessions</button>' +
        '<button class="btn sm quiet" type="button" data-act="open" data-what="logs" data-key="open-logs">' + icon('folder') + 'Open the logs folder</button></div>' +
      '<section class="lmain" aria-labelledby="lh-t">' +
        '<header class="lhead"></header>' +
        '<div class="ltools">' +
          '<div class="seg sm" role="radiogroup" aria-label="Show" data-seg="filter">' + radio('all', 'All', true) + radio('warn', 'Warnings', false) + radio('error', 'Errors', false) + '</div>' +
          '<label class="search">' + icon('search') + '<input type="search" data-in="search" placeholder="Search" aria-label="Search the log" autocomplete="off" spellcheck="false">' +
            '<span class="hits" aria-live="polite"></span>' +
            '<button class="ib sm" type="button" data-act="hit" data-d="-1" aria-label="Previous match">' + icon('chevU') + '</button>' +
            '<button class="ib sm" type="button" data-act="hit" data-d="1" aria-label="Next match">' + icon('chevD') + '</button></label>' +
          '<button class="live" type="button" data-act="follow" aria-pressed="true" hidden><span class="ld" aria-hidden="true"></span><span class="lt">Live</span></button>' +
        '</div>' +
        '<div class="lview" tabindex="0" role="region" aria-label="Log lines"><div class="lspacer"><div class="lrows"></div></div><p class="lempty" hidden></p></div>' +
        '<footer class="lfoot"><span class="lcount"></span><button class="btn sm" type="button" data-act="jump" hidden></button></footer>' +
      '</section></div>';
  }

  const logBox = () => DRAWERS.log.body;
  // the width of one character of the log's type, for its sideways scroll (measured again at a new Text size)
  function measureLogChar(body) {
    const probe = document.createElement('span');
    probe.className = 'ln-t';
    probe.style.cssText = 'position:absolute;visibility:hidden;white-space:pre;padding:0';
    probe.textContent = '0000000000';
    // (in the box, not among the rows, which paintLog takes away and adds by position)
    $('.lview', body).appendChild(probe);
    requestAnimationFrame(() => { const w = probe.getBoundingClientRect().width / 10; if (w > 0) L.charW = w; probe.remove(); drawLog(false); });
  }
  function renderLog(body, s) {
    if (!body.__built) {
      body.innerHTML = logSkeleton();
      body.__built = true;
      const v = $('.lview', body);
      v.addEventListener('scroll', onLogScroll, { passive: true });
      measureLogChar(body);
    }
    if (L.auto) { const a = autoId(s); if (a && a !== L.id) pick(a, true); }
    patch($('.sess', body), sessHTML(s));
    // (no game session yet: said under the list; comparing waits for two finished ones)
    $('.sess-empty', body).hidden = (s.sessions || []).some((x) => x.kind === 'game');
    const cmp = $('[data-act="logCompare"]', body), few = cmpSessions().length < 2;
    if (few) cmp.setAttribute('aria-disabled', 'true'); else cmp.removeAttribute('aria-disabled');
    cmp.title = few ? 'Comparing needs two finished game sessions.' : 'Two to four sessions side by side: their figures and what each ran with';
    logHead(body);
    logTools();
    drawLog(false);
  }

  function logTools() {
    const box = logBox();
    if (!box.__built) return;
    const ct = (k, v) => { $('[data-ct="' + k + '"]', box).textContent = L.id && (L.loaded || L.lines.length) ? n(v) : ''; };
    ct('all', L.counts[0] + L.counts[1] + L.counts[2]); ct('warn', L.counts[1] + L.counts[2]); ct('error', L.counts[2]);
    $('.ltools', box).hidden = !L.id;
    hitsUi(); followUi(); footUi();
  }
  function hitsUi() {
    const box = logBox();
    const out = $('.hits', box);
    out.textContent = !L.q ? '' : L.hits.length ? (L.hit + 1) + ' of ' + n(L.hits.length) : 'No match';
    $$('[data-act="hit"]', box).forEach((b) => { if (L.hits.length) b.removeAttribute('aria-disabled'); else b.setAttribute('aria-disabled', 'true'); b.hidden = !L.q; });
  }
  function followUi() {
    const b = $('.live', logBox());
    b.hidden = !isLive(sessionById(L.id));
    b.setAttribute('aria-pressed', String(L.follow));
    $('.lt', b).textContent = L.follow ? 'Live' : 'Paused';
    b.title = L.follow ? 'New lines scroll into view. Press to pause.' : 'Press to follow the new lines again.';
    if (L.follow) L.unseen = 0;
  }
  function footUi() {
    const box = logBox();
    const shown = L.rows.length;
    let t = L.foot;
    if (!t && !L.loaded && L.id && L.lines.length) t = 'Reading the log… ' + plural(L.lines.length, 'line', 'lines') + ' so far';
    else if (!t && shown) t = L.filter === 'all' ? plural(shown, 'line', 'lines') : n(shown) + ' of ' + plural(L.lines.length, 'line', 'lines');
    $('.lcount', box).textContent = t;
    const j = $('[data-act="jump"]', box);
    j.hidden = L.follow || !L.unseen;
    j.innerHTML = icon('chevD') + plural(L.unseen, 'new line', 'new lines');
  }

  function pick(id, auto) {
    L.auto = !!auto;
    if (!id || id === L.id) return;
    Object.assign(L, { id: id, lines: [], lv: [], counts: [0, 0, 0], rows: [], hits: [], hit: -1, maxLen: 0, unseen: 0, loaded: false, gone: false, follow: true, foot: '' });
    send('logWatch', { id: id });
    if (openId === 'log' && S) renderLog(logBox(), S);
    drawLog(true);
  }

  // The host sends a log in parts (5000 lines or 1 MiB at most) and the next only once this one is taken in ("logAck",
  // a moment later so the page paints between parts); a part of another log (one the Log left) is let go.
  function addLines(m) {
    if (m.id !== L.id) return;
    if (m.seq) setTimeout(() => send('logAck', { id: m.id, seq: m.seq }), 16);
    if (m.reset) Object.assign(L, { lines: [], lv: [], counts: [0, 0, 0], rows: [], hits: [], hit: -1, maxLen: 0, unseen: 0, loaded: false, gone: !!m.gone });
    const q = L.q.toLowerCase();
    let shown = 0;
    (m.lines || []).forEach((t) => {
      const i = L.lines.length, v = level(t);
      L.lines.push(t); L.lv.push(v); L.counts[v]++;
      const st = reStamp.exec(t), len = st ? t.length - st[1].length + 8 : t.length;      // (as shown: the stamp is 8 wide)
      if (len > L.maxLen) L.maxLen = len;
      if (passes(i)) {
        L.rows.push(i); shown++;
        // (a search looks in the line as shown, its stamp as the local time, where its marks are drawn)
        if (q && shortStamp(t).toLowerCase().indexOf(q) >= 0) L.hits.push(L.rows.length - 1);
      }
    });
    if (m.end) L.loaded = true;
    if (!L.follow) L.unseen += shown;
    if (L.q && L.hit < 0 && L.hits.length) L.hit = 0;
    if (openId !== 'log') return;
    logHead(logBox());
    logTools();
    drawLog(L.follow);
  }

  function refilter() {
    L.rows = [];
    for (let i = 0; i < L.lines.length; i++) if (passes(i)) L.rows.push(i);
    research();
  }
  function research() {
    const q = L.q.toLowerCase();
    L.hits = [];
    if (q) for (let r = 0; r < L.rows.length; r++) if (shortStamp(L.lines[L.rows[r]]).toLowerCase().indexOf(q) >= 0) L.hits.push(r);
    L.hit = L.hits.length ? 0 : -1;
    if (openId === 'log') { logHead(logBox()); logTools(); }
    if (L.hit >= 0) goHit(0); else drawLog(L.follow);
  }
  function goHit(d) {
    if (!L.hits.length) return;
    L.hit = (L.hit + d + L.hits.length) % L.hits.length;
    if (L.follow) { L.follow = false; followUi(); }
    const box = logBox(), v = $('.lview', box);
    toBottom = false;
    sizeLog(box);       // (a filter just widened has more rows than the box was made for)
    scrollTo_(v, Math.max(0, L.hits[L.hit] * ROW - v.clientHeight / 2));
    hitsUi(); footUi();
    drawLog(false);
  }
  SEGS.filter = (value) => { L.filter = value; refilter(); };
  let searchTimer = 0;
  INPUTS.search = (el) => {
    clearTimeout(searchTimer);
    searchTimer = setTimeout(() => { searchTimer = 0; L.q = el.value; research(); }, 140);
  };

  // the lines: only those in view (and 15 either side) are in the page, the rest is a tall empty box. (Chromium can't
  // make a box much taller than 33 million px: a log longer than MAXH keeps its box at MAXH, its scroll spread over
  // the rows.)
  const MAXH = 15e6;
  let programmatic = false, drawQueued = false, toBottom = false;
  // px of the rows per px the box scrolls: 1, unless the rows are taller than MAXH
  function logScale(v) {
    const full = L.rows.length * ROW, h = v.clientHeight;
    return full > MAXH && h < MAXH ? (full - h) / (MAXH - h) : 1;
  }
  function sizeLog(box) { $('.lspacer', box).style.height = Math.min(L.rows.length * ROW, MAXH) + 'px'; }
  // y: px down the rows (a row is ROW)
  function scrollTo_(v, y) {
    y = Math.max(0, Math.min(y / logScale(v), v.scrollHeight - v.clientHeight));
    if (Math.abs(v.scrollTop - y) < 1) return;
    programmatic = true;
    v.scrollTop = y;
  }
  function drawLog(bottom) {
    toBottom = toBottom || bottom;
    if (drawQueued) return;
    drawQueued = true;
    requestAnimationFrame(() => { drawQueued = false; const b = toBottom; toBottom = false; paintLog(b); });
  }
  function paintLog(bottom) {
    const box = logBox();
    if (openId !== 'log' || !box.__built) return;
    const v = $('.lview', box), spacer = $('.lspacer', box), rowsEl = $('.lrows', box);
    const gutter = String(L.lines.length || 1).length;
    sizeLog(box);
    spacer.style.width = Math.ceil((gutter + 3 + L.maxLen) * L.charW + 48) + 'px';
    spacer.style.setProperty('--ln-gutter', (gutter + 2) + 'ch');
    if (bottom && L.follow) scrollTo_(v, Infinity);
    const real = v.scrollTop, k = logScale(v), top = real * k, H = v.clientHeight || 600;
    const first = Math.max(0, Math.floor(top / ROW) - 15), last = Math.min(L.rows.length, Math.ceil((top + H) / ROW) + 15);
    rowsEl.style.transform = 'translateY(' + (k === 1 ? first * ROW : real + first * ROW - top) + 'px)';
    const q = L.q, ql = q.toLowerCase(), cur = L.hit >= 0 ? L.hits[L.hit] : -1;
    const line = (r) => {
      const i = L.rows[r], t = shortStamp(L.lines[i]);
      const div = document.createElement('div');
      div.className = 'ln' + (r === cur ? ' is-hit' : '');
      if (L.lv[i]) div.dataset.lv = L.lv[i];
      if (t.charAt(0) === '#' || t.charAt(0) === '>') div.dataset.meta = '';
      const num = document.createElement('span'); num.className = 'ln-n'; num.textContent = i + 1;
      const txt = document.createElement('span'); txt.className = 'ln-t';
      if (ql) {
        const low = t.toLowerCase();
        let at = 0, j;
        while ((j = low.indexOf(ql, at)) >= 0) {
          if (j > at) txt.appendChild(document.createTextNode(t.slice(at, j)));
          const mk = document.createElement('mark'); mk.textContent = t.slice(j, j + q.length); txt.appendChild(mk);
          at = j + q.length;
        }
        if (at < t.length) txt.appendChild(document.createTextNode(t.slice(at)));
      } else txt.textContent = t;
      div.appendChild(num); div.appendChild(txt);
      return div;
    };
    const rows = (from, to) => { const f = document.createDocumentFragment(); for (let r = from; r < to; r++) f.appendChild(line(r)); return f; };
    // The rows already in the page stay (a selection in them lasts through new lines, the state's redraws and a
    // scroll); only those that came into the window are made. Another log, filter, search or match: all made again.
    const was = rowsEl.__w;
    if (was && was.lines === L.lines && was.rows === L.rows && was.q === q && was.cur === cur && first < was.last && last > was.first) {
      for (let r = was.first; r < first; r++) rowsEl.removeChild(rowsEl.firstChild);
      for (let r = last; r < was.last; r++) rowsEl.removeChild(rowsEl.lastChild);
      if (first < was.first) rowsEl.insertBefore(rows(first, was.first), rowsEl.firstChild);
      if (last > was.last) rowsEl.appendChild(rows(was.last, last));
    } else {
      rowsEl.textContent = '';
      rowsEl.appendChild(rows(first, last));
    }
    rowsEl.__w = { lines: L.lines, rows: L.rows, q: q, cur: cur, first: first, last: last };
    const empty = $('.lempty', box);
    let msg = '';
    if (!L.id) msg = 'A log appears here each time you play.';
    else if (L.gone) msg = 'This log is no longer in the logs folder.';
    else if (L.loaded && !L.lines.length) msg = 'This log is empty.';
    else if (L.loaded && !L.rows.length) msg = L.filter === 'warn' ? 'No warnings or errors in this log.' : 'No errors in this log.';
    else if (!L.loaded && !L.lines.length) msg = 'Reading the log…';
    empty.hidden = !msg;
    empty.textContent = msg;
  }
  // On screen a line's stamp is its local time (19:13:40), the day being in the header; copy and export keep the line.
  // (a search runs it over every line: one formatter, and the time said once for each second, as many lines share one)
  const reStamp = /^(\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d(?:\.\d+)?Z)(\s)/;
  const stampFmt = new Intl.DateTimeFormat('en-GB', { hour: 'numeric', minute: 'numeric', second: 'numeric', hour12: false });
  let stampSec = '', stampSaid = '';
  function shortStamp(t) {
    const m = reStamp.exec(t);
    if (!m) return t;
    const sec = m[1].slice(0, 19);
    if (sec !== stampSec) { const d = new Date(sec + 'Z'); stampSec = sec; stampSaid = isNaN(d) ? '' : stampFmt.format(d); }
    return stampSaid ? stampSaid + t.slice(m[1].length) : t;
  }

  function onLogScroll() {
    const v = this;
    if (programmatic) { programmatic = false; drawLog(false); return; }
    const atBottom = v.scrollTop + v.clientHeight >= v.scrollHeight - ROW;
    if (L.follow && !atBottom) { L.follow = false; followUi(); footUi(); }
    else if (!L.follow && atBottom && L.hit < 0) { L.follow = true; followUi(); footUi(); }
    drawLog(false);
  }
  function setFollow(on) { L.follow = on; followUi(); footUi(); drawLog(on); }

  let footTimer = 0;
  // (the footer's count is no live region, as it changes with every line a running game writes: what a press did is
  // said once, here)
  function footSay(t, ms) {
    L.foot = t;
    if (t) say(t);
    if (logBox().__built) footUi();
    clearTimeout(footTimer);
    if (ms) footTimer = setTimeout(() => { L.foot = ''; if (logBox().__built) footUi(); }, ms);
  }
  function copyLines(el) {
    const text = L.rows.map((i) => L.lines[i]).join('\r\n');
    copyText(text, el);
    flash(el, true, 'Copied ' + plural(L.rows.length, 'line', 'lines'));
  }
  // Text to the clipboard through the host. Another program can hold the clipboard: the host's answer {type: 'copied',
  // ok, error} then says no, and that replaces the "Copied" the button that asked shows.
  let copyAsk = null;
  function copyText(text, from) { copyAsk = from; send('copy', { text: text }); }
  function copied(m) {
    const from = copyAsk;
    copyAsk = null;
    if (m.ok !== false) return;
    flash(from, false, 'Not copied', m.error || '');
  }
  // Every copy button says what came of it on itself, for 2 s ("Not copied": 4 s, the reason on its tooltip), and once
  // to a screen reader. Its own markup and title are kept from before the first answer, so a second answer in that time
  // never keeps "Copied" as the one to go back to.
  function flash(el, ok, said, why) {
    say(said);
    if (!el || !el.isConnected) return;
    if (!el.__was) el.__was = [el.innerHTML, el.getAttribute('title')];
    el.innerHTML = icon(ok ? 'check' : 'x') + '<span>' + (ok ? 'Copied' : 'Not copied') + '</span>';
    if (!ok && why) el.title = why;
    clearTimeout(el.__t);
    el.__t = setTimeout(() => {
      const was = el.__was;
      el.__was = null;
      if (!was || !el.isConnected) return;
      el.innerHTML = was[0];
      if (was[1] == null) el.removeAttribute('title'); else el.title = was[1];
    }, ok ? 2000 : 4000);
  }

  drawer('log', {
    title: 'Log',
    width: 'log',
    open: function (opts, s) {
      send('sessions');
      let to = null, auto = false;
      if (opts.id) to = opts.id;
      else if (s && (L.auto || !L.id)) { to = autoId(s); auto = true; }
      if (to && to !== L.id) pick(to, auto);
      else {
        // the same log as when the Log closed: its lines are still here, the host goes on where it stopped (or sends
        // all of it again, a reset, when it can't)
        if (to) L.auto = auto;
        if (L.id) send('logWatch', { id: L.id, resume: true });
      }
      drawLog(L.follow);
    },
    // closed: the host stops reading (a part on its way is still taken in), keeping its place for a reopen
    close: function () { send('logClose'); },
    render: renderLog,
    message: function (m) {
      if (m.type === 'log') { addLines(m); return true; }
      if (m.type === 'exporting') footSay('Saving the log…', 0);
      if (m.type === 'exported') footSay('', 0);
      return false;
    },
    keydown: function (e) {
      const box = logBox();
      if ((e.ctrlKey || e.metaKey) && shortcutKey(e) === 'f') { e.preventDefault(); const q = $('[data-in="search"]', box); q.focus(); q.select(); return true; }
      const t = e.target;
      if (t.matches && t.matches('[data-in="search"]')) {
        if (e.key === 'Enter') {
          e.preventDefault(); clearTimeout(searchTimer); searchTimer = 0;
          if (L.q !== t.value) { L.q = t.value; research(); } else goHit(e.shiftKey ? -1 : 1);
          return true;
        }
        if (e.key === 'Escape' && t.value) { e.preventDefault(); t.value = ''; L.q = ''; research(); return true; }
        return false;
      }
      const li = t.closest && t.closest('.ses');
      if (li) {
        const all = $$('.ses', box), i = all.indexOf(li);
        if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); pick(li.dataset.id, false); return true; }
        const j = e.key === 'ArrowDown' ? i + 1 : e.key === 'ArrowUp' ? i - 1 : e.key === 'Home' ? 0 : e.key === 'End' ? all.length - 1 : null;
        if (j == null) return false;
        e.preventDefault();
        const to = all[Math.max(0, Math.min(all.length - 1, j))];
        pick(to.dataset.id, false);
        const f = $('.ses[data-id="' + to.dataset.id + '"]', box);
        if (f) f.focus();
        return true;
      }
      return false;
    },
  });

  // ================================================================ said aloud
  // What a click did, for a screen reader: a status line of its own, outside the app (a dialog makes the app inert).
  const sayEl = document.createElement('p');
  sayEl.className = 'sr';
  sayEl.setAttribute('role', 'status');
  sayEl.setAttribute('aria-live', 'polite');
  document.body.appendChild(sayEl);
  let sayTimer = 0;
  function say(t) { sayEl.textContent = ''; clearTimeout(sayTimer); sayTimer = setTimeout(() => { sayEl.textContent = t; }, 60); }

  // ================================================================ the dialog, confirmations, the export

  const modal = $('#modal');
  let dlg = null, dlgFocus = null, dlgKey = null, dlgTyped = false;
  // o: {title, lead, body (HTML), yes, no, danger, onYes, onNo, onOpen(bodyEl), wait (a spinner beside the title),
  // job (the job it waits on: closeWait), wide, cmp (Compare sessions' width)}. A dialog opened over another replaces
  // it: the one replaced gets no onNo.
  function dialog(o) {
    // (a key being changed ends: the keys pressed from now on are the dialog's)
    if (capture) endCapture(false);
    if (modal.hidden) { dlgFocus = document.activeElement; dlgKey = dlgFocus && (dlgFocus.getAttribute('data-key') || dlgFocus.getAttribute('data-act')); }
    // (one that replaces another, as a result replaces its spinner: the focus moves inside the same sheet, so the new
    // title is said)
    else say(o.title);
    $('#dlg-h').innerHTML = (o.wait ? icon('spin', 'spin') : '') + esc(o.title);
    $('#dlg-lead').textContent = o.lead || '';
    $('#dlg-body').onchange = null;
    $('#dlg-body').innerHTML = o.body || '';
    $('.dialog', modal).classList.toggle('is-wide', !!o.wide);          // (room for a release's notes)
    $('.dialog', modal).classList.toggle('is-cmp', !!o.cmp);
    const yes = $('#dlg-yes'), no = $('#dlg-no');
    yes.textContent = o.yes || '';
    yes.hidden = !o.yes;
    yes.disabled = false;                     // (the import's list turns it off while no save is on)
    yes.className = 'btn ' + (o.danger ? 'danger-fill' : 'light');
    no.textContent = o.no || '';
    no.hidden = !o.no;
    $('.dlg-foot', modal).hidden = !o.yes && !o.no;
    dlg = o;
    dlgTyped = false;
    modal.hidden = false;
    app.inert = true;
    if (o.onOpen) o.onOpen($('#dlg-body'));
    // The heading and the buttons stay put; only the words between them scroll. Text taller than its room opens at
    // its top and takes the focus, so the arrow keys and Page Down read on (Tab still reaches every button).
    const sheet = $('.dialog', modal), scroll = $('#dlg-scroll');
    scroll.scrollTop = 0;
    const long = scroll.scrollHeight > scroll.clientHeight + 1;
    scroll.tabIndex = long ? 0 : -1;
    (long ? scroll : o.no ? no : o.yes ? yes : sheet).focus({ preventScroll: true });
  }
  function closeDialog(yes) {
    if (modal.hidden) return;
    modal.hidden = true;
    app.inert = false;
    const o = dlg || {};
    dlg = null;
    // focus back where it was; that control redrawn meanwhile: its new self (same data-key), else the open drawer's close
    let back = dlgFocus && document.contains(dlgFocus) ? dlgFocus : null;
    if (!back && dlgKey) back = $('[data-key="' + dlgKey + '"]', app) || $('[data-act="' + dlgKey + '"]', app);
    if ((!back || back.closest('[inert]')) && openId) back = $('.dh [data-act="close"]', DRAWERS[openId].el);
    if (back && !back.closest('[inert]')) back.focus({ preventScroll: true });
    const f = yes ? o.onYes : o.onNo;
    if (f) f();
  }
  $('#dlg-yes').addEventListener('click', () => closeDialog(true));
  $('#dlg-no').addEventListener('click', () => closeDialog(false));
  // a click on the dimmed page around the dialog is its No (not while it waits on the host, not a drag that began
  // inside it, such as selecting the details' text, and not once something was typed in it: a profile's name, a
  // switch's value)
  let downOnBackdrop = false;
  modal.addEventListener('pointerdown', (e) => { downOnBackdrop = e.target === modal; });
  modal.addEventListener('click', (e) => {
    const ok = downOnBackdrop && e.target === modal && dlg && !dlg.wait && !dlgTyped;
    downOnBackdrop = false;
    if (ok) closeDialog(false);
  });
  $('#dlg-body').addEventListener('input', (e) => { if (e.target.matches('input:not([type="range"]), textarea')) dlgTyped = true; });

  // the steps that need a yes first
  function confirmStep(cmd) {
    if (cmd === 'stopGame') {
      // (while it starts or prepares its graphics there is no play to lose yet)
      const st = S && S.busy && S.busy.stage, prep = st === 'starting' || st === 'compiling';
      dialog({
        title: 'Stop the game?', lead: prep ? 'The game closes right away, before it is ready.' : 'The game closes right away. Progress since your last save is lost.',
        yes: 'Stop the game', no: prep ? 'Keep waiting' : 'Keep playing', danger: true, onYes: () => send('stopGame'),
      });
    }
    // (the host clears a cache only with confirmed: true, sent from these yeses and from nowhere else; each names the
    // folder it deletes)
    else if (cmd === 'clearPipelines') clearAsk('pipelines', 'The next start takes longer while the game prepares its graphics again.');
    else if (cmd === 'clearDstorage') clearAsk('dstorage', 'Deletes the game data LARPSLOP decoded and kept. Nothing is compiled again. The game decodes the data again as you play, ' +
        'and the cache fills up again.');
    else if (cmd === 'clearShaders') clearAsk('shaders', 'The next start takes longer while the game rebuilds its shaders.');
  }
  function clearAsk(what, lead) {
    const act = { pipelines: 'clearPipelines', shaders: 'clearShaders', dstorage: 'clearDstorage' }[what];
    const at = ((S && S.paths) || {}).cache, size = ((S && S.caches) || {})[what];
    dialog({
      title: 'Clear the ' + cacheName(what) + (size != null ? ' (' + sizeText(size) + ')' : '') + '?', lead: lead,
      body: at ? '<p class="dlg-path">' + pathHTML(at + '\\' + what) + '</p>' : '',
      onOpen: (b) => requestAnimationFrame(() => fitPaths(b)),
      yes: 'Clear', no: 'Cancel', danger: true, onYes: () => send(act, { confirmed: true }),
    });
  }

  // Export: what goes in, the switch that hides names and folders (on), then the host's save dialog, then what came of it.
  const hooks = {};
  let exportId = null, exportHide = true;
  function exportLog(id) {
    if (hooks.exportLog) return hooks.exportLog(id);
    exportId = id;
    dialog({
      title: 'Export the log',
      lead: 'One ZIP file for a bug report: this session’s log, any crash and stall reports, the settings and ' +
        'a summary of this PC. Nothing is sent anywhere.',
      body: '<label class="opt two"><button class="tog" type="button" role="switch" data-act="tog" data-key="exp-hide" id="exp-hide" aria-checked="' + exportHide + '"><i></i></button>' +
        '<span><b>Hide my user name and folders</b><small>They become &lt;user&gt;, &lt;pc&gt; and &lt;folder&gt;. The game’s own folder stays as it is.</small></span></label>',
      yes: 'Choose where to save…', no: 'Cancel',
      onYes: () => { const t = $('#exp-hide'); exportHide = !t || t.getAttribute('aria-checked') === 'true'; send('export', { id: exportId, hide: exportHide }); },
    });
  }
  // the host's save dialog said yes: the .zip is being written. Its Cancel (exportStop): the host answers at once,
  // `stopped`, and keeps a file of that name that was there; one finished first comes as usual.
  // (Hide: the import's way out while the host works, which it can't be told to stop; what comes of it opens in a
  // dialog of its own)
  const HIDE = 'Hide';
  function exporting() { dialog({ title: 'Saving the log', wait: true, job: 'export', no: 'Cancel', onNo: () => send('exportStop') }); }
  // a wait the host's answer ends (its job stopped, or its picker closed with no choice): closed quietly if it is that
  // job's, with no Cancel sent again
  function closeWait(job) { if (dlg && dlg.wait && dlg.job === job) { dlg.onNo = null; closeDialog(false); } }
  function exported(m) {
    if (m.cancelled || m.stopped) { closeWait('export'); return; }
    if (m.ok) dialog({
      title: 'Log saved', lead: (m.name || 'The ZIP file') + (m.bytes ? ', ' + sizeText(m.bytes) : '') + '.',
      body: (m.folder ? '<p class="dlg-path">' + pathHTML(m.folder) + '</p>' : '') +
        '<p class="dlg-note">' + (m.hidden ? 'Your user name and folders were replaced.' : 'Nothing was hidden.') + '</p>' +
        (exportId && exportId !== LAUNCHER_LOG ? '<button class="btn sm quiet dlg-link" type="button" data-act="copySummary" data-key="exp-summary" data-id="' + esc(exportId) +
          '" title="A short summary of this session for a bug report, with your user name and folders removed">' + icon('sum') + '<span>Copy summary</span></button>' : ''),
      onOpen: (b) => requestAnimationFrame(() => fitPaths(b)),
      yes: 'Show in folder', no: 'Done', onYes: () => send('open', { what: 'export' }),
    });
    else {
      // (the log itself gone from the logs folder (the host's `gone`): no other folder helps, so no Try again. A save
      // Windows refused (the host's `denied`, in any language) said plainly; the error as it came in the details)
      const gone = !!m.gone;
      problem({
        title: 'The log wasn’t saved', lead: gone ? 'That log is gone from the logs folder.' :
          (m.denied ? 'Windows didn’t allow saving there.' : 'Something went wrong while saving it.') + ' Pick another folder and try again.',
        details: m.error && !gone ? 'LARPSLOP ' + ((S && S.version) || '') + ', exporting a log\nError: ' + m.error : '',
        yes: gone ? '' : 'Try again…', onYes: () => { if (exportId) send('export', { id: exportId, hide: exportHide }); },
      });
    }
  }

  // "Copy summary": the host makes a session's few lines (always with the names and folders taken out) and puts them
  // on the clipboard; the button says what came of it for 2.5 s.
  let summaryKey = '';
  function copySummary(el) {
    if (!el.dataset.id) return;
    summaryKey = el.dataset.key || '';
    send('copySummary', { id: el.dataset.id });
  }
  function summaryCopied(m) {
    const el = summaryKey ? $('[data-key="' + summaryKey + '"]') : null;
    summaryKey = '';
    // (not copied: the host's plain words; .NET's own, paths hidden, on the button's tooltip as details)
    const why = m.ok ? '' : m.gone ? 'That log is gone from the logs folder.' : 'The summary wasn’t copied: ' + (m.error || 'something unexpected went wrong.');
    flash(el, !!m.ok, m.ok ? 'Summary copied. Paste it into the chat or a bug report.' : why, why + (m.details ? '\n' + m.details : ''));
  }

  // ---------------------------------------------------------------- a crash, in full
  // "What happened and what to try" (the home after a crash, a crashed session in the Log): the cause in plain words,
  // the steps for that cause (with their buttons), the facts as one block to copy, and the session's summary, log and
  // export. A step's button closes the dialog first (data-act="crashDo" data-do="<act>"), except Copy.

  // the session by its log's id: the list's entry, with what the run that just ended knows over it
  function crashSession(id) {
    const ls = S && S.lastSession;
    const own = ls && (id ? ls.log === id : true) ? ls : null;
    const listed = id ? sessionById(id) : null;
    if (!own && !listed) return null;
    return Object.assign({}, listed || {}, own || {}, { id: id || (own && own.log) || (listed && listed.id) || '' });
  }

  // the steps worth trying, most likely first: {t: words, act: [data-do, label] | null}
  function crashSteps(x) {
    const c = x.cause || {}, id = c.id || '', out = [];
    const step = (t, act) => out.push({ t: t, act: act || null });
    const st = x.stats || {}, over = st.cardSamples > 0 && st.cardOverSamples > 0;
    const safe = () => step('Start once without Extra switches or troubleshooting settings' + safeWith(S) + '.', ['playSafe', 'Safe start']);
    const report = () => { if (x.id) step('If the crash happens again, include the log or summary in your report.'); };
    switch (id) {
      case 'vcrt':
        step('Install the Microsoft Visual C++ Redistributable (x64), then play again.', ['vcredist', 'Get the runtime']);
        break;
      case 'cpu':
        step('No setting changes this. The game needs a processor with AVX2: every Intel Core from 4th gen on and every AMD Ryzen has it.');
        break;
      case 'os':
        step('Update Windows (Settings → Windows Update), and install the latest Visual C++ Redistributable (x64).', ['vcredist', 'Get the runtime']);
        break;
      case 'commit':
        step('Let Windows manage the page file size (Virtual memory in Windows’ advanced system settings), and keep free space on its drive.');
        step('Close other large programs (browsers, other games) before playing.');
        break;
      case 'version':
        step('LARPSLOP runs one version of the game. Choose the folder of that version. The README says which version it is.', ['pickGame', 'Choose game folder…']);
        break;
      case 'files':
        step('Extract the whole LARPSLOP ZIP again into a new folder, then copy your settings over or set them again.');
        break;
      case 'oldgpu': case 'nodevice': case 'nomesh':
        step('Install the newest graphics driver from your card maker’s site (AMD, NVIDIA or Intel), then play again.');
        if (id === 'nodevice') step('Check that the D3D12 folder is beside larp.exe. If it isn’t, extract the whole LARPSLOP ZIP again.');
        if (id === 'nomesh') step('The game needs mesh shaders (Shader Model 6.6). Older cards can’t run it at any setting.');
        break;
      case 'gpu-removed': case 'driver':
        step(id === 'driver' ? 'Update the graphics driver from your card maker’s site, then play again.'
          : 'Update the graphics driver, and undo any overclock or undervolt for a test.');
        if (over) step('Try a lower resolution, or reduce Texture detail in Settings → Display → Advanced graphics.', ['displaySettings', 'Display settings']);
        if (id === 'gpu-removed' && c.meshRetry) step('The card stopped at a mesh draw seen in similar crashes. Test once without that shader. Some graphics may be missing.', ['playMesh', 'Test without shader']);
        if (!x.dred) step('Record what the graphics card was doing if it stops again.', ['playDred', 'Play with crash data']);
        safe();
        report();
        break;
      case 'title': case 'self': case 'panic': case 'abort': case 'error':
        safe();
        if (id === 'error' && c.line) step('larp.exe said: “' + String(c.line).replace(/^\s*Error:\s*/i, '') + '”. If it names a file or folder, check that it is there and readable.');
        report();
        break;
      default:
        // (no Safe launch here: it runs the same backup first)
        if (x.how === 'backup') {
          step('Open Settings → Game and check Automatic backups. The drive they go to needs free space, and the saves must not be open in another program.', ['settingsGame', 'Game settings']);
        } else if (x.how === 'failed') {
          if (x.id) step('Check the last lines of the log for startup errors.', ['openLog', 'Open log']);
          if (failsOf(S).length) step('System information says what this PC lacks for the game.', ['pcCheck', 'System information']);
          safe();
        } else {
          safe();
          if (!x.dred) step('Play once with the crash data on, then export the log: it says more about a crash in the graphics card.', ['playDred', 'Play with crash data']);
          report();
        }
    }
    return out;
  }

  // the facts as text, to copy into a report (the summary says more; these are what this screen shows)
  function crashFacts(x) {
    const c = x.cause || {}, L_ = [];
    // (a start the launcher refused has no log and no run: this launcher and this game folder are what it had)
    const run = x.run || (!x.id && S ? { launcher: S.version, game: (S.game || {}).version } : {});
    L_.push('LARPSLOP ' + (run.launcher || 'version unavailable') + ', game ' + (run.game || 'version unavailable'));
    if (x.start) L_.push('Session: ' + whenText(x.start));
    L_.push('Result: ' + (HOW[x.how] || x.how || 'not recorded') + (x.seconds != null ? ' after ' + mins(x.seconds) : ''));
    if (c.id) L_.push('Cause: ' + (CAUSE_SHORT[c.id] || c.id) + ' (' + c.id + ')');
    if (c.reason) L_.push('Reason: ' + c.reason + (REMOVED[c.reason] ? ', ' + REMOVED[c.reason] : ''));
    if (c.module) L_.push('Module: ' + c.module);
    if (c.where) L_.push('Card was in: ' + c.where);
    if (c.line) L_.push('Line: ' + c.line);
    if (x.code && x.code !== '0') L_.push('Exit: ' + codeText(x.code));
    const mem = cardMemText(x.stats);
    if (mem) L_.push(mem);
    if (x.fsr) L_.push('Upscaler: ' + x.fsr);
    if (x.generator) L_.push('Frame generator: ' + x.generator);
    if (x.rates) L_.push('Last sample: ' + x.rates);
    if (x.stats && x.stats.fpsAvg != null) L_.push('Frame rate: ' + fps(x.stats.fpsAvg) + ' fps on average');
    L_.push('Crash data: ' + (x.dred ? 'on' : 'off'));
    if (x.missing && x.missing.length) L_.push('Missing: ' + x.missing.join(', '));
    if (x.text) L_.push('Said: ' + x.text);
    if (x.id) L_.push('Log: ' + x.id);
    return L_.join('\n');
  }

  function crashDetails(id) {
    const x = crashSession(id);
    if (!x) return;
    const steps = crashSteps(x), playing = !!(S && S.busy);
    const btn = (a) => {
      const off = playing && /^(playSafe|playDred|playMesh)$/.test(a[0]);
      return '<button class="btn sm" type="button" data-act="crashDo" data-do="' + a[0] + '" data-id="' + esc(x.id) + '" data-key="crash-' + a[0] + '"' +
        (off ? ' aria-disabled="true" title="' + esc(busyWhy(S) || 'Close the game first.') + '"' : '') + '>' + esc(a[1]) + '</button>';
    };
    const list = steps.length ? '<h4 class="sgrp">What to try</h4><ol class="crash-steps">' +
      steps.map((p) => '<li><span>' + esc(p.t) + '</span>' + (p.act ? btn(p.act) : '') + '</li>').join('') + '</ol>' : '';
    const tools = x.id && x.id !== LAUNCHER_LOG ? '<div class="crash-tools">' +
      '<button class="btn sm quiet" type="button" data-act="copySummary" data-key="crash-summary" data-id="' + esc(x.id) + '" title="A short summary of this session for a bug report, with your user name and folders removed">' +
        icon('sum') + '<span>Copy summary</span></button>' +
      '<button class="btn sm quiet" type="button" data-act="crashDo" data-do="openLog" data-id="' + esc(x.id) + '" data-key="crash-openLog">' + icon('log') + '<span>Open log</span></button>' +
      '<button class="btn sm quiet" type="button" data-act="crashDo" data-do="export" data-id="' + esc(x.id) + '" data-key="crash-export">' + icon('up') + '<span>Export log…</span></button>' +
      '</div>' : '';
    dialog({
      title: x.how === 'failed' || x.how === 'backup' ? 'The game didn’t start' : 'The game stopped',
      lead: x.how === 'failed' ? endedSay(x).how : troubleWords(x),
      body: list + '<h4 class="sgrp">Details</h4><div class="dlg-err"><pre class="dlg-err-t" tabindex="0" aria-label="Details">' + esc(crashFacts(x)) + '</pre>' +
        '<button class="btn sm quiet" type="button" data-act="copyDetails" data-key="copy-details">' + icon('copy') + '<span>Copy details</span></button></div>' + tools,
      wide: true, no: 'Close',
    });
  }
  // a step's button: the dialog closes, then the step (Safe launch asks in its own dialog)
  function crashDo(el) {
    const what = el.dataset.do, id = el.dataset.id;
    if (el.getAttribute('aria-disabled') === 'true') return;
    closeDialog(false);
    if (what === 'openLog') openDrawer('log', { id: id });
    else if (what === 'export') exportLog(id);
    else if (what === 'playSafe') playSafe();
    else if (what === 'playMesh') playMesh();
    else if (what === 'playDred') playDred();
    else if (what === 'vcredist') send('open', { what: 'vcredist' });
    else if (what === 'displaySettings') openDrawer('settings', { cat: 'display' });
    else if (what === 'settingsGame') settingsGame();
    else if (what === 'pickGame') send('pickGame');
    else if (what === 'pcCheck') openDrawer('pc');
  }

  // "Game settings" after a failed automatic backup: Settings, Game, its Automatic backups row (the failure's line in it)
  // in view and its choice taking the focus, at any window and text size
  function settingsGame() {
    openDrawer('settings', { cat: 'game' }, false, 'pick-autoBackups');
    const g = $('#d-settings .spane-in [data-set="autoBackups"]'), row = g && g.closest('.srow');
    if (row) row.scrollIntoView({ block: 'nearest' });
  }

  // A step that failed, or found nothing: what happened and what to do in plain words, then the details as they came,
  // to select or copy into a bug report or the chat. o: {title, lead, body (HTML, above the details), details (text),
  // yes, onYes}; without a yes its one button is Close.
  function problem(o) {
    dialog({
      title: o.title, lead: o.lead,
      body: (o.body || '') + (o.details ? '<div class="dlg-err"><pre class="dlg-err-t" tabindex="0" aria-label="Details">' + esc(o.details) + '</pre>' +
        '<button class="btn sm quiet" type="button" data-act="copyDetails" data-key="copy-details">' + icon('copy') + '<span>Copy details</span></button></div>' : ''),
      yes: o.yes || 'Close', no: o.yes ? 'Close' : '', onYes: o.yes ? o.onYes : null,
    });
  }

  // ================================================================ importing saves
  // What to choose (a folder, or a .zip), the host's picker, "Looking for saves", what was found (each save on or off,
  // and what of the player's it replaces), "Importing", then what came of it. The host only imports saves its own
  // look found, by name, and moves any save of the player's it replaces to a backups folder first.

  const SAVES_AT = '<span class="mono nw">data\\7952987A\\saves</span>';
  let importToken = null;
  function importStart() {
    dialog({
      title: 'Import saves',
      lead: 'Choose the folder your saves are in, or a ZIP of them. You’ll see what’s in it before anything is copied.',
      body: '<p class="dlg-note">From another build (larp, for example): its ' + SAVES_AT + ' folder, or any folder above it. Extract a .rar or .7z first.</p>' +
        '<button class="btn sm quiet dlg-link" type="button" data-act="importZip" data-key="import-zip">Choose a ZIP instead…</button>',
      yes: 'Choose a folder…', no: 'Cancel',
      onYes: () => send('importSaves', { from: 'folder' }),
    });
  }
  const importLabel = (k) => (k === 1 ? 'Import 1 save' : 'Import ' + k + ' saves');
  const closeFirst = { title: 'Close the game first', lead: 'Saves can’t be imported while the game runs: it reads and writes them.' };

  // the host's look: begun, cancelled, or what it found
  // (the look's Cancel: the host stops at its next folder; an answer that was already on its way is dropped)
  let lookStopAsked = false;
  function saveScan(m) {
    if (m.cancelled) { lookStopAsked = false; closeWait('look'); return; }
    if (m.state === 'looking') {
      lookStopAsked = false;
      dialog({ title: m.zip ? 'Opening the ZIP' : 'Looking for saves', wait: true, job: 'look', no: 'Cancel',
               onNo: () => { lookStopAsked = true; send('importStop'); } });
      return;
    }
    if (lookStopAsked) { lookStopAsked = false; if (m.ok) send('importCancel'); return; }
    if (m.kind === 'busy') { problem(closeFirst); return; }
    if (m.kind === 'gone') { problem({ title: 'That backup is gone', lead: 'Its folder isn’t in the backups any more. Nothing was changed.' }); return; }
    if (m.kind === 'error') {
      problem({ title: m.zip ? 'The ZIP couldn’t be opened' : 'The folder couldn’t be searched', lead: m.words + ' Nothing was changed.',
                details: m.details, yes: 'Choose again…', onYes: importStart });
      return;
    }
    if (m.kind === 'own') {
      dialog({ title: 'These are LARPSLOP’s own saves', lead: 'The only saves in that folder are the ones LARPSLOP already keeps. Choose the folder of the saves you want to bring in: another build’s, or a download.',
               yes: 'Choose again…', no: 'Close', onYes: importStart });
      return;
    }
    if (!m.ok) { noneFound(m); return; }
    chooseSaves(m);
  }

  function noneFound(m) {
    const broken = m.broken || [];
    // (what a save is: under the title where nothing was found; in the details where a save is incomplete, under what
    // it is missing)
    const FORMAT = 'A save is a folder like SARC0001~f3a9b5e1a0576e49 with a v1 folder in it (or v2, v3…) that holds a file named manifest and files named 0, 1…';
    const details = ['LARPSLOP ' + ((S && S.version) || '') + ', importing saves', 'Looked in: ' + m.from,
      'Folders searched: ' + n(m.looked) + (m.cut ? ' (stopped at the limit)' : ''), 'Saves found: none']
      .concat(broken.map((b) => 'Incomplete: ' + b)).concat(broken.length ? ['', FORMAT] : []).join('\n');
    const missing = broken.slice(0, 3).map((b) => '<span class="mono">' + esc(b) + '</span>').join('<br>') + (broken.length > 3 ? '<br>and ' + (broken.length - 3) + ' more' : '');
    problem({
      title: !broken.length ? 'No saves found there' : broken.length === 1 ? 'That save isn’t complete' : 'Those saves aren’t complete',
      lead: broken.length ? (broken.length === 1 ? 'It looks like a save, but part of it is missing, so it can’t be imported.' : 'They look like saves, but parts of them are missing, so they can’t be imported.')
                          : 'Nothing in that ' + (m.zip ? 'ZIP' : 'folder') + ' is a save.',
      body: broken.length ? '<p class="dlg-note">' + missing + '</p>'
        : '<p class="dlg-note">A save is a folder like <span class="mono nw">SARC0001~f3a9b5e1a0576e49</span> with a <span class="mono">v1</span> folder in it (or v2, v3…) ' +
          'that holds a file named <span class="mono">manifest</span> and files named 0, 1… Another build keeps them in its ' + SAVES_AT + ' folder.</p>',
      details: details, yes: 'Choose again…', onYes: importStart,
    });
  }

  // one save found: on or off, its names, time and size, what it replaces (warned when the player's is newer), and
  // whether it's encrypted. One that would put an older save over a newer one of the player's starts off.
  const svNewer = (v) => !!(v.replaces && v.yoursWhen && Date.parse(v.yoursWhen) > Date.parse(v.when));
  function saveRow(v, i) {
    const name = v.display || v.name;
    const bits = [v.name !== name ? esc(v.name) : '', esc(whenText(v.when)), esc(sizeText(v.bytes))].filter(Boolean).join(SEP);
    let what = '<small class="sv-new">New here</small>';
    const newer = svNewer(v);
    if (v.replaces) {
      const yours = v.yours && v.yours !== name ? ' “' + esc(v.yours) + '”' : '';
      what = '<small class="' + (newer ? 'sv-warn' : 'sv-rep') + '">' + (newer ? icon('bang') : '') + '<span>Replaces yours' + yours +
        (v.yoursWhen ? (newer ? ', which is newer (' + esc(whenText(v.yoursWhen)) + '), so it starts off' : ' from ' + esc(whenText(v.yoursWhen))) : '') + '</span></small>';
    }
    const enc = v.encrypted ? '<small class="sv-warn">' + icon('lock') + '<span>Encrypted by another build, so it may not load here</span></small>' : '';
    return '<li' + (newer ? ' class="is-off"' : '') + '><button class="tog sm" type="button" role="switch" aria-checked="' + !newer + '" data-act="svPick" data-name="' + esc(v.name) + '" id="sv-' + i +
      '" aria-label="Import ' + esc(name) + '"><i></i></button><label class="sv-t" for="sv-' + i + '"><b>' + esc(name) + '</b><small>' + bits + '</small>' + what + enc + '</label></li>';
  }

  function chooseSaves(m) {
    importToken = m.token;
    const saves = m.saves || [], broken = m.broken || [];
    let body = '<p class="dlg-path">' + pathHTML(m.from) + '</p><ul class="svl">' + saves.map(saveRow).join('') + '</ul>';
    if (saves.some((v) => v.replaces)) body += '<p class="dlg-note">Any of your saves it replaces is moved to a backups folder first.</p>';
    if (saves.some((v) => v.encrypted)) body += '<p class="dlg-warn">' + icon('lock') + '<span>An encrypted save was made by a build that encrypts saves, such as the regular larp build. ' +
      'LARPSLOP reads unencrypted saves, so it may not load. If it doesn’t, your save it replaced is in the backups.</span></p>';
    const left = [];
    if (m.older) left.push(plural(m.older, 'older copy', 'older copies') + ' of the same saves');
    if (broken.length) left.push(plural(broken.length, 'folder', 'folders') + ' that ' + (broken.length === 1 ? 'isn’t a complete save' : 'aren’t complete saves') +
      ' (' + esc(broken.slice(0, 2).join('; ')) + (broken.length > 2 ? '; …' : '') + ')');
    if (left.length) body += '<p class="dlg-note">Left out: ' + left.join(', and ') + '.</p>';
    const older = saves.filter(svNewer).length, on = saves.length - older;
    const where = m.zip ? ' in the ZIP' : '';
    dialog({
      title: saves.length === 1 ? 'Import this save?' : 'Import these saves?',
      lead: saves.length === 1 ? '1 save found' + where + '.' : saves.length + ' saves found' + where + '. Turn off any you don’t want.',
      body: body, yes: on ? importLabel(on) : 'Import', no: 'Cancel',
      onOpen: (b) => { $('#dlg-yes').disabled = !on; requestAnimationFrame(() => fitPaths(b)); },
      onYes: () => {
        const names = svPicks().filter((t) => t.getAttribute('aria-checked') === 'true').map((t) => t.dataset.name);
        if (names.length) send('importSavesGo', { token: importToken, names: names }); else send('importCancel');
      },
      onNo: () => send('importCancel'),
    });
  }
  const svPicks = () => $$('#dlg-body .svl [data-act="svPick"]');

  // what came of the import
  function saveImport(m) {
    if (m.state === 'importing') { dialog({ title: m.count === 1 ? 'Importing the save' : 'Importing ' + m.count + ' saves', wait: true, no: HIDE }); return; }
    if (m.kind === 'busy') { problem(closeFirst); return; }
    const backups = '<button class="btn sm quiet dlg-link" type="button" data-act="open" data-what="backups" data-key="open-backups">' + icon('folder') + 'Show the backups</button>';
    if (m.ok) {
      dialog({
        title: m.count === 1 ? 'Save imported' : m.count + ' saves imported',
        lead: (m.count === 1 ? 'It’s' : 'They’re') + ' in LARPSLOP’s saves now. Start the game and load from its menu.',
        body: m.replaced ? '<p class="dlg-note">' + (m.replaced === 1 ? 'The save it replaced is' : 'The ' + m.replaced + ' saves it replaced are') +
          ' in the backups folder:</p><p class="dlg-path">' + pathHTML(m.backup || '') + '</p>' + backups : '',
        onOpen: (b) => requestAnimationFrame(() => fitPaths(b)),
        yes: 'Done',
      });
      return;
    }
    problem({
      title: m.undone ? 'The saves weren’t imported' : 'The import stopped part-way',
      lead: m.words + (m.undone ? ' Nothing was changed: your saves are as they were.' : ' Not everything could be put back. Your saves that were being replaced are in the backups folder.'),
      body: m.undone ? '' : backups, details: m.details, yes: m.undone ? 'Try again…' : '', onYes: importStart,
    });
  }

  // ================================================================ the save manager
  // "Manage": the player's saves (name, id, time, size, encrypted or not) and the backups the imports made, each with
  // Restore (the host looks through that backup and the import's own list and yes follow). "Back up": the host's save
  // dialog, then a .zip that Import takes back as it is.

  function managedRow(v) {
    const name = v.display || v.name;
    const bits = [v.name !== name ? esc(v.name) : '', esc(whenText(v.when)), esc(sizeText(v.bytes))].filter(Boolean).join(SEP);
    const enc = v.encrypted ? '<small class="sv-warn">' + icon('lock') + '<span>Encrypted by another build, so it may not load here</span></small>' : '';
    return '<li><span class="sv-t"><b>' + esc(name) + '</b><small>' + bits + '</small>' + enc + '</span></li>';
  }
  function backupRow(b) {
    const saves = b.saves || [], names = saves.map((v) => v.display || v.name);
    const shown = names.slice(0, 3).map(esc).join(', ') + (names.length > 3 ? ' and ' + (names.length - 3) + ' more' : '');
    return '<li><span class="sv-t"><b>' + esc(whenText(b.when)) + '</b><small>' +
      (b.automatic ? 'Automatic' + SEP + esc(sizeText(b.bytes)) : plural(saves.length, 'save', 'saves') + ': ' + shown) + '</small></span>' +
      '<button class="btn sm quiet" type="button" data-act="svRestore" data-id="' + esc(b.id) + '" data-key="sv-restore-' + esc(b.id) + '" title="See what it holds and choose what to bring back">' +
      icon('undo') + '<span>Restore</span></button></li>';
  }
  function savesList(m) {
    // (its Cancel, savesReadStop: the host answers at once, `stopped`, with nothing read)
    if (m.state === 'reading') { dialog({ title: 'Reading your saves', wait: true, job: 'read', no: 'Cancel', onNo: () => send('savesReadStop') }); return; }
    if (m.stopped) { closeWait('read'); return; }
    if (!m.ok) { problem({ title: 'Your saves couldn’t be read', lead: (m.words || 'Something went wrong.') + ' Nothing was changed.' }); return; }
    const saves = m.saves || [], backups = m.backups || [];
    // (no Back up while the game runs or the caches move, as the host refuses it then: the lead says why it isn't there)
    const st = S && S.busy && S.busy.stage;
    const bwhy = st === 'moving' ? 'To back them up to a ZIP, wait until the caches have moved.'
      : /^(running|starting|compiling)$/.test(st || '') ? 'To back them up to a ZIP, close the game first: it writes the saves while it runs.' : '';
    let body = '<h4 class="sgrp">Your saves</h4>' + (saves.length ? '<ul class="svl svm">' + saves.map(managedRow).join('') + '</ul>'
      : '<p class="dlg-note">No saves yet. Play, or bring some in with Import.</p>');
    body += '<h4 class="sgrp">Backups</h4>' + (backups.length
      ? '<p class="dlg-note">Restore lets you choose which saves to bring back. LARPSLOP keeps a backup of any save you replace.</p>' +
        '<ul class="svl svm">' + backups.map(backupRow).join('') + '</ul>'
      : '<p class="dlg-note">None. An import moves the saves it replaces here, so nothing is lost.</p>');
    body += '<button class="btn sm quiet dlg-link" type="button" data-act="open" data-what="backups" data-key="open-backups">' + icon('folder') + 'Show the backups folder</button>';
    dialog({
      title: 'Manage saves', lead: saves.length ? plural(saves.length, 'save', 'saves') + ' in LARPSLOP’s saves folder.' + (bwhy ? ' ' + bwhy : '') : '',
      body: body, wide: true,
      yes: saves.length && !bwhy ? 'Back up to a ZIP…' : '', no: 'Close',
      onYes: () => send('backupSaves'),
    });
  }
  // the backup .zip: being written, then what came of it. Its Cancel (backupStop) is answered once the packing stops
  // between two files, `stopped`, no ZIP left there; one finished first comes as usual.
  function saveBackup(m) {
    if (m.cancelled || m.stopped) { closeWait('backup'); return; }
    if (m.state === 'saving') { dialog({ title: 'Backing up your saves', wait: true, job: 'backup', no: 'Cancel', onNo: () => send('backupStop') }); return; }
    // (the host's refusal says which: "moving" while the caches move, "busy" while the game runs)
    if (m.kind === 'moving') { problem({ title: 'The caches are being moved', lead: 'Back up the saves once the move has finished.' }); return; }
    if (m.kind === 'busy') { problem({ title: 'Close the game first', lead: 'Saves can’t be backed up while the game runs: it writes them.' }); return; }
    if (m.ok) {
      say(m.count === 1 ? 'Save backed up' : m.count + ' saves backed up');
      dialog({
        title: m.count === 1 ? 'Save backed up' : m.count + ' saves backed up', lead: (m.name || 'The ZIP file') + (m.bytes ? ', ' + sizeText(m.bytes) : '') + '.',
        body: (m.folder ? '<p class="dlg-path">' + pathHTML(m.folder) + '</p>' : '') +
          '<p class="dlg-note">To bring them back, here or on another PC: Settings → Game → Saves → Import, then choose this ZIP.</p>',
        onOpen: (b) => requestAnimationFrame(() => fitPaths(b)),
        yes: 'Show in folder', no: 'Done', onYes: () => send('open', { what: 'saveZip' }),
      });
      return;
    }
    if (m.kind === 'none') { problem({ title: 'No saves to back up', lead: 'LARPSLOP’s saves folder holds no complete save yet.' }); return; }
    problem({ title: 'The backup wasn’t saved', lead: (m.words || 'Something went wrong.') + ' No ZIP was left behind, and your saves are as they were.',
              details: m.details, yes: 'Try again…', onYes: () => send('backupSaves') });
  }

  // ================================================================ input

  // Play from anywhere: the first start asks for the folder, then finishes the setup, then plays.
  let pickedHere = false, setupSent = false, playAfterSetup = false;
  function play() {
    if (!S) return;
    if (S.lastSession) endedSeen = S.lastSession.at;
    if (S.firstStart) {
      if (!S.game || !S.game.set) { pickedHere = true; send('pickGame'); return; }
      if (!setupSent) { setupSent = true; send('finishSetup', { shortcut: wantShortcut }); }
      playAfterSetup = true;
      render(S);
      return;
    }
    send('play');
  }
  // the stage after a crash: the same run once more, with the card's crash data on
  function playDred() {
    if (!S || S.firstStart) return;
    if (S.lastSession) endedSeen = S.lastSession.at;
    send('playDred');
  }
  function playMesh() {
    if (!S || S.firstStart || S.busy || playWhy(S)) return;
    dialog({ title: 'Test without one mesh shader?', lead: 'This run skips every draw that uses the suspect shader and records GPU crash data. Objects or effects may disappear. The crash may still happen. Normal Play restores the shader.',
      yes: 'Play once', no: 'Cancel', onYes: () => {
        if (S.lastSession) endedSeen = S.lastSession.at;
        if (openId) closeDrawer();
        send('playMesh');
      } });
  }
  // What a Safe start turns off besides the Extra switches and the troubleshooting settings (PlaySettings.Safe clears
  // every Advanced setting and turns Speed-ups off): the performance settings on now. Each is part of the shader cache's
  // key, so that start rebuilds some shaders, and the next normal start rebuilds them again.
  function safeOff(s) {
    const set = (s && s.settings) || {}, compat = !!set.compatibilityMode, out = [];
    if (set.speedUps && !compat) out.push('Speed-ups');
    if (set.rx7900XtTuning && !compat) out.push('RX 7900 XT optimizations');
    if (compat) out.push('Compatibility mode');
    return out;
  }
  const safeWith = (s) => { const off = safeOff(s); return off.length ? ', and with ' + joinAnd(off) + ' off' : ''; };
  function playSafe() {
    if (!S || S.firstStart || S.busy || playWhy(S)) return;
    const off = safeOff(S);
    dialog({ title: 'Safe start', lead: 'Starts the game once without Extra switches, troubleshooting settings or your own compilation settings.' +
      (off.length ? ' It also turns off ' + joinAnd(off) + ' for that start. That rebuilds some shaders, so that start takes longer, and so does the next normal one.' : '') +
      ' Your picture settings and saves stay in use.',
      yes: 'Play once', no: 'Cancel', onYes: () => {
        if (S.lastSession) endedSeen = S.lastSession.at;
        if (openId) closeDrawer();
        send('playSafe');
      } });
  }

  // what a data-act does; LarpSlop.act(name, fn) adds one (fn(el, event))
  const ACTS = {
    drawer: (el) => { const id = el.dataset.drawer; if (openId === id) closeDrawer(); else openDrawer(id); },
    close: () => closeDrawer(),
    pickGame: () => { if (S && S.firstStart) pickedHere = true; send('pickGame'); },
    pickProfile: () => send('pickProfile'),
    play: play,
    playSafe: playSafe,
    choosePreset: choosePreset,
    profiles: manageProfiles,
    loadProfile: (el) => useProfile(el, 'load'),
    restoreProfile: (el) => useProfile(el, 'restore'),
    replaceProfile: (el) => useProfile(el, 'replace'),
    deleteProfile: (el) => useProfile(el, 'delete'),
    resetCategory: resetCategory,
    copySummary: (el) => copySummary(el),
    recheck: () => send('checkPc'),
    stopGame: () => confirmStep('stopGame'),
    vcredist: () => send('open', { what: 'vcredist' }),
    // the project's page on GitHub, to star it (the host's own address, never one from the page)
    star: () => send('open', { what: 'github' }),
    export: (el) => exportLog(el.dataset.id),
    openLog: (el) => openDrawer('log', { id: el.dataset.id }),
    crashDetails: (el) => crashDetails(el.dataset.id || ''),
    crashDo: crashDo,
    'shortcut-choice': (el) => { wantShortcut = !wantShortcut; el.setAttribute('aria-checked', String(wantShortcut)); },
    // a switch: flips; with data-set="<key>" it is a setting the host keeps
    tog: (el) => {
      const on = el.getAttribute('aria-checked') !== 'true';
      el.setAttribute('aria-checked', String(on));
      const st = el.previousElementSibling;
      if (st && st.classList.contains('state')) st.textContent = on ? 'On' : 'Off';
      // (data-invert: the switch shows the setting's opposite, "Phone and TV sound" on for dspConvolveOff false)
      if (el.dataset.set) setting(el.dataset.set, el.dataset.invert ? !on : on);
    },
    // Settings
    cat: (el) => showCat(el.dataset.cat, false),
    findSwitch: findSwitch,
    settingHit: (el) => {
      kq = '';
      showCat(el.dataset.id, false);
      const hit = $$(labels, DRAWERS.settings.body)[Number(el.dataset.index)];
      if (!hit) return;
      const detail = hit.closest('details');
      if (detail) detail.open = true;
      // (the focus on the row's first control that works, so Enter, Space or the next Tab act on the setting found; a
      // row with none, or none that works now, takes the focus as a whole)
      const row = hit.closest('.srow, .krow') || hit;
      const tabs = $$('button, summary, input, textarea, select, [tabindex="0"]', row).filter((x) => !x.disabled && x.tabIndex >= 0 && x.offsetParent !== null);
      const go = tabs.filter((x) => x.getAttribute('aria-disabled') !== 'true')[0] || tabs[0];
      if (go) go.focus({ preventScroll: true });
      else { if (row !== hit) row.tabIndex = -1; row.focus({ preventScroll: true }); }
      row.scrollIntoView({ block: 'center' });
    },
    pickCache: () => send('pickCache'),
    defaultCache: () => send('defaultCache'),
    shortcut: (el) => {
      const make = el.getAttribute('aria-checked') !== 'true';
      el.setAttribute('aria-checked', String(make));
      const st = el.previousElementSibling;
      if (st && st.classList.contains('state')) st.textContent = make ? 'On' : 'Off';
      send('shortcut', { make: make });
      // (the host answers with a state: drawn from it even when it is the same as before, as after a Desktop that could
      // not be written, so the switch shows whether the shortcut is there)
      const pane = el.closest('.spane-in');
      if (pane) pane.__html = null;
    },
    open: (el) => send('open', { what: el.dataset.what }),
    clearPipelines: () => confirmStep('clearPipelines'),
    clearShaders: () => confirmStep('clearShaders'),
    clearDstorage: () => confirmStep('clearDstorage'),
    // the caches: measured again; moved (the host's folder picker and check first, then its confirm: cacheMove)
    cacheSizes: () => send('sizes'),
    moveCaches: () => send('moveCaches'),
    // the move's Cancel while it checks or copies (the host stops at its next file and deletes the copy)
    moveStop: () => { if (moveStopAsked) return; moveStopAsked = true; send('moveCachesStop'); if (S) { renderStage(S); renderDrawers(S); } },
    // Settings, Controls
    capture: keyCapture,
    keyDefault: keyDefault,
    keyAdd: (el) => startCapture(el.dataset.id, true),
    keyNone: keyNone,
    keysDefault: keysDefault,
    ctog: ctlToggle,
    // updates
    update: (el) => { if (!updFresh(el)) updateDialog(); },
    updCheck: () => send('updateCheck'),
    updPage: (el) => { if (!updFresh(el)) send('open', { what: 'release' }); },
    updNotes: (el) => { if (updFresh(el)) return; updatedSeen = true; whatsNew(); if (S) renderUpdate(S); },
    whatsNew: () => whatsNew(),
    // the version that is downloaded: its notes, kept from the look at the releases; without them, its page
    newNotes: () => {
      const u = (S && S.update) || {};
      if (!u.notes) { send('open', { what: 'release' }); return; }
      dialog({ title: 'What’s new in LARPSLOP ' + u.version, body: notesBox(u.notes, 'Release notes'), yes: 'Close', wide: true });
    },
    // a note's button in System information: Settings at its tab, the group the note is about open and in view
    goSettings: (el) => {
      const group = el.dataset.group;
      if (group) openGroups.set(group, true);
      openDrawer('settings', { cat: el.dataset.cat });
      const d = group && document.getElementById(group);
      if (d) { d.open = true; d.scrollIntoView({ block: 'start' }); }
    },
    settingsGame: () => settingsGame(),
    updNotesPage: () => send('open', { what: 'notes' }),
    // the Log
    logPick: (el) => pick(el.dataset.id, false),
    logCopy: (el) => copyLines(el),
    follow: () => setFollow(!L.follow),
    jump: () => { setFollow(true); $('.lview', logBox()).focus(); },
    paceNote: () => { paceOpen = !paceOpen; logHead(logBox()); },
    hit: (el) => goHit(Number(el.dataset.d)),
    // importing saves
    importSave: () => importStart(),
    importZip: () => { closeDialog(false); send('importSaves', { from: 'zip' }); },
    // the save manager
    savesManage: () => send('savesList'),
    backupSaves: () => send('backupSaves'),
    svRestore: (el) => { const id = el.dataset.id; closeDialog(false); send('restoreBackup', { id: id }); },
    svPick: (el) => {
      const on = el.getAttribute('aria-checked') !== 'true';
      el.setAttribute('aria-checked', String(on));
      el.closest('li').classList.toggle('is-off', !on);
      const k = svPicks().filter((t) => t.getAttribute('aria-checked') === 'true').length, yes = $('#dlg-yes');
      yes.textContent = k ? importLabel(k) : 'Import';
      yes.disabled = !k;
    },
    // an error's details to the clipboard (through the host), the button saying so for 2 s
    copyDetails: (el) => {
      const t = $('.dlg-err-t', el.closest('.dlg-err'));
      if (!t) return;
      copyText(t.textContent.replace(/\r?\n/g, '\r\n'), el);
      flash(el, true, 'Details copied');
    },
  };
  // the Log's comparing of sessions (logCompare and its dialog)
  Object.assign(ACTS, {
    logCompare: () => logCompare(),
    cmpPick: (el) => {
      const id = el.dataset.id, i = cmpIds.indexOf(id);
      if (i >= 0) cmpIds.splice(i, 1); else if (cmpIds.length < CMP_MOST) cmpIds.push(id);
      cmpRedraw();
    },
    cmpEvery: () => { cmpEvery = !cmpEvery; cmpRedraw(); },
  });

  document.addEventListener('click', (e) => {
    const seg = e.target.closest('.seg [role="radio"]');
    if (seg) { segPick(seg); return; }
    const a = e.target.closest('[data-act]');
    if (!a || a.disabled || a.getAttribute('aria-disabled') === 'true') return;
    const f = ACTS[a.dataset.act];
    if (f) { e.preventDefault(); f(a, e); }
  });

  // a segmented control is a radio group (click, or the arrow keys); with data-set="<key>" on the group, a setting;
  // with data-seg="<name>", SEGS[name](value)
  function segPick(b) {
    if (b.getAttribute('aria-disabled') === 'true') return;
    const g = b.closest('.seg');
    if (b.getAttribute('aria-checked') === 'true') return;
    $$('[role="radio"]', g).forEach((x) => { const on = x === b; x.setAttribute('aria-checked', String(on)); x.tabIndex = on ? 0 : -1; });
    applyChoice(g, b.dataset.value);
  }
  function applyChoice(g, value) {
    if (g.dataset.set === 'textSize') applyTextSize(value);       // (at once; the host's state says it again)
    if (g.dataset.set) setting(g.dataset.set, value);
    if (g.dataset.seg && SEGS[g.dataset.seg]) SEGS[g.dataset.seg](value);
  }

  document.addEventListener('input', (e) => { const k = e.target.dataset && e.target.dataset.in; if (k && INPUTS[k]) INPUTS[k](e.target, e); });
  document.addEventListener('focusout', (e) => { const k = e.target.dataset && e.target.dataset.in; if (k && BLURS[k]) BLURS[k](e.target, e); });

  // a shortcut's key, lower case: the character the layout types where it is Latin (an AZERTY comma is where it is
  // printed), else the US key at its place (Ctrl+L on a Cyrillic or Greek layout)
  function shortcutKey(e) {
    if (/^[\x21-\x7e]$/.test(e.key || '')) return e.key.toLowerCase();
    const c = e.code || '';
    return /^Key[A-Z]$/.test(c) ? c.slice(3).toLowerCase() : c === 'Comma' ? ',' : '';
  }

  document.addEventListener('keydown', (e) => {
    if (!modal.hidden) {
      // (a dialog that waits on the host closes only by its own button: Cancel, or Hide while the work goes on)
      if (e.key === 'Escape') { e.preventDefault(); if (!dlg || !dlg.wait || dlg.no) closeDialog(false); }
      else if (e.key === 'Tab') trap(e, $('.dialog', modal));
      return;
    }
    // Ctrl+, Settings, Ctrl+L the log, Ctrl+I system information (pressed again: closed); not while typing or a key is being
    // changed, nor before the first start's setup
    if (e.ctrlKey && !e.altKey && !e.shiftKey && !e.metaKey && !capture && S && !S.firstStart && !(e.target.closest && e.target.closest('input, textarea'))) {
      const k = shortcutKey(e), to = k === ',' ? 'settings' : k === 'l' ? 'log' : k === 'i' ? 'pc' : '';
      if (to) { e.preventDefault(); if (openId === to) closeDrawer(); else openDrawer(to); return; }
    }
    const seg = e.target.closest && e.target.closest('.seg [role="radio"]');
    if (seg && /^Arrow/.test(e.key)) {
      const all = $$('[role="radio"]', seg.closest('.seg')).filter((x) => x.getAttribute('aria-disabled') !== 'true');
      const d = e.key === 'ArrowRight' || e.key === 'ArrowDown' ? 1 : -1;
      const next = all[(all.indexOf(seg) + d + all.length) % all.length];
      if (next) { e.preventDefault(); next.focus(); segPick(next); }
      return;
    }
    if (openId) {
      const spec = DRAWERS[openId];
      if (spec.keydown && spec.keydown(e) === true) return;
      if (e.key === 'Escape') { e.preventDefault(); closeDrawer(); }
      else if (e.key === 'Tab') trap(e, spec.el);
    }
  });

  // Tab and Shift+Tab stay inside a drawer or the dialog: from the last stop to the first and back. The focus on
  // something that is no stop itself (a row found by the settings search, the sheet of a long dialog) goes on from
  // where it is: the browser's own Tab does that; from outside the box it starts at its first or last stop.
  function trap(e, box) {
    const f = $$('button, summary, [href], input, textarea, select, [tabindex]', box)
      .filter((x) => !x.disabled && !x.hidden && x.tabIndex >= 0 && x.offsetParent !== null);
    if (!f.length) return;
    const a = document.activeElement, i = f.indexOf(a);
    if (i < 0 && a && box.contains(a)) {
      // (the browser goes on from it; only past the box's ends does it wrap)
      const after = f.filter((x) => a.compareDocumentPosition(x) & Node.DOCUMENT_POSITION_FOLLOWING);
      if (e.shiftKey && after.length === f.length) { e.preventDefault(); f[f.length - 1].focus(); }
      else if (!e.shiftKey && !after.length) { e.preventDefault(); f[0].focus(); }
      return;
    }
    if (e.shiftKey && i <= 0) { e.preventDefault(); f[f.length - 1].focus(); }
    else if (!e.shiftKey && (i === f.length - 1 || i < 0)) { e.preventDefault(); f[0].focus(); }
  }

  // No browser behaviour inside the launcher: no context menu, no file dropped onto the window.
  document.addEventListener('contextmenu', (e) => { if (!e.target.closest('textarea, input')) e.preventDefault(); });
  document.addEventListener('dragover', (e) => e.preventDefault());
  document.addEventListener('drop', (e) => e.preventDefault());

  // ================================================================ messages

  // Settings, Game, Text size: the words of Settings, the Log and the dialogs at 100, 115 or 130% (app.css --ts; the
  // home screen keeps its own). The host writes it on <html> before the first frame; a change is put on here.
  function applyTextSize(v) {
    v = TEXT_SIZES.indexOf(String(v)) >= 0 ? String(v) : '100';
    ROW = Math.round(20 * Number(v) / 100);
    if (v === (root.getAttribute('data-text-size') || '100')) return;
    if (v === '100') root.removeAttribute('data-text-size'); else root.setAttribute('data-text-size', v);
    // (what was measured in the old size: the log's character, the paths cut to fit)
    if (logBox().__built) measureLogChar(logBox());
    requestAnimationFrame(() => {
      if (openId) fitPaths(DRAWERS[openId].el);
      if (!modal.hidden) fitPaths($('#dlg-body'));
    });
  }

  function render(s) {
    applyTextSize(s.settings && s.settings.textSize);
    app.classList.toggle('is-private', !!s.privateTest);
    if (!S && s.privateTest) wantShortcut = false;
    const gameWas = !!(S && S.busy && /^(starting|compiling|running)$/.test(S.busy.stage || ''));
    S = s;
    // the first start: the folder picked here and accepted finishes the setup at once, with the shortcut choice
    if (s.firstStart && s.game && s.game.set && !s.game.offered && !s.setupError && pickedHere && !setupSent) {
      setupSent = true;
      send('finishSetup', { shortcut: wantShortcut });
    }
    if (!s.firstStart) setupSent = false;
    if (playAfterSetup && !s.firstStart && !s.busy) { playAfterSetup = false; send('play'); }
    renderStage(s);
    renderUpdate(s);
    renderDrawers(s);
    tick();
    // the game has ended with Settings open: the caches it grew measured again (a clear or a move measures itself)
    if (gameWas && !s.busy && openId === 'settings') send('sizes');
    // the drawer open when the launcher last closed comes back once (not on the first start, not while the game runs)
    if (!lastTabDone) {
      lastTabDone = true;
      const t = s.settings && s.settings.lastTab, st = s.busy && s.busy.stage;
      if (!openId && !s.firstStart && (t === 'settings' || t === 'log') && st !== 'running' && st !== 'starting') openDrawer(t, null, true);
      // (a fresh window with no drawer: the focus on Play, or what stands in its place, so Enter plays. Its ring waits
      // for the first key, as Windows hides keyboard cues until then: cue-off)
      const a = document.activeElement, f = !openId && modal.hidden && (!a || a === document.body) && stageFocus();
      if (f) f.focus({ preventScroll: true });
    }
  }
  let lastTabDone = false;
  // The focus ring is the keyboard's: hidden from the window's start and at every click (a dialog a click opens puts
  // the focus on its words or its No without a ring), shown again at the next key. cue-off on <html>, as the dialog
  // lies outside .app.
  root.classList.add('cue-off');
  document.addEventListener('keydown', () => root.classList.remove('cue-off'), true);
  document.addEventListener('pointerdown', () => root.classList.add('cue-off'), true);

  function receive(m) {
    if (!m || !m.type) return;
    if (m.type === 'settingResult') { settingResult(m); return; }
    if (m.type === 'catalog') { catalog = m.entries; if (dlg && dlg.catalogReady) dlg.catalogReady(); return; }
    if (m.type === 'setupFailed') { pickedHere = setupSent = playAfterSetup = false; return; }
    if (m.type === 'state') { render(m.state); return; }
    if (m.type === 'tab') {                     // (the tabs: play, settings, log)
      if (m.tab === 'play') closeDrawer(); else if (DRAWERS[m.tab]) openDrawer(m.tab, null, true);
      return;
    }
    const ids = Object.keys(DRAWERS);
    for (let i = 0; i < ids.length; i++) { const d = DRAWERS[ids[i]]; if (d.message && d.message(m, S) === true) return; }
    if (m.type === 'exporting') exporting();
    if (m.type === 'exported') exported(m);
    if (m.type === 'summaryCopied') summaryCopied(m);
    if (m.type === 'copied') copied(m);
    if (m.type === 'saveScan') saveScan(m);
    if (m.type === 'saveImport') saveImport(m);
    if (m.type === 'savesList') savesList(m);
    if (m.type === 'ask' && m.what === 'stopGame') confirmStep('stopGame');
    if (m.type === 'saveBackup') saveBackup(m);
    if (m.type === 'cacheMove') cacheMove(m);
    if (m.type === 'oldCaches') oldCaches(m);
    if (m.type === 'error') hostError(m);
  }

  // A command of the page's that failed in the host (its own words, by the exception's kind): said in a problem
  // dialog with what was being done. (The setup's own commands answer under the game folder instead.)
  const CMD_WORDS = table({
    pickCache: 'The cache folder wasn’t changed', defaultCache: 'The cache folder wasn’t changed', moveCaches: 'The caches weren’t moved',
    moveCachesGo: 'The caches weren’t moved', clearPipelines: 'The pipeline cache wasn’t cleared', clearShaders: 'The shader cache wasn’t cleared',
    clearDstorage: 'The stream cache wasn’t cleared', oldCachesDelete: 'The old caches weren’t deleted', open: 'The folder didn’t open',
    shortcut: 'The desktop shortcut wasn’t changed', export: 'The log wasn’t exported', copySummary: 'The summary wasn’t copied',
    importSaves: 'The saves weren’t imported', importSavesGo: 'The saves weren’t imported', backupSaves: 'The saves weren’t backed up',
    restoreBackup: 'The backup wasn’t restored', savesList: 'The saves couldn’t be listed', set: 'The setting wasn’t saved',
    profile: 'The profile wasn’t changed', updateCheck: 'The update check failed', updateApply: 'The update wasn’t installed',
    checkPc: 'The PC check failed', play: 'The game didn’t start', playSafe: 'The game didn’t start', playDred: 'The game didn’t start',
  });
  function hostError(m) {
    problem({ title: CMD_WORDS[m.cmd] || 'That didn’t work', lead: m.words || 'Something unexpected went wrong. launcher.log in the logs folder has the details.' });
  }

  // The caches left in the folder Change folder or Use default just left: named with their size, deleted only from
  // this dialog's yes (the host's token), or only named, with the folder to open, where LARPSLOP won't delete.
  function oldCaches(m) {
    const where = m.dir ? '<p class="dlg-path">' + pathHTML(m.dir) + '</p>' : '';
    const fit = (b) => requestAnimationFrame(() => fitPaths(b));
    const lead = 'The folder you left still holds ' + sizeText(m.bytes) + ' of caches. The game won’t use them while the caches are in the new folder.';
    if (m.state === 'offer' && m.canDelete && m.token) {
      dialog({
        title: 'Delete the old caches?', lead: lead, body: where, onOpen: fit,
        yes: 'Delete', no: 'Keep them', danger: true,
        onYes: () => send('oldCachesDelete', { token: m.token }),
      });
    } else if (m.state === 'offer') {
      dialog({
        title: 'Old caches left behind', lead: lead + ' LARPSLOP won’t delete files in that folder. Delete them yourself if you don’t need them.',
        body: where, onOpen: fit,
        yes: 'Open folder', no: 'Close',
        onYes: () => send('open', { what: 'oldCache' }),
      });
    } else if (m.state === 'failed') {
      problem({ title: 'The old caches weren’t deleted', lead: m.words || 'Not all the old caches could be deleted.' });
    } else if (m.state === 'done') {
      savedSay('Old caches deleted');
    }
  }

  // Moving the caches (the host's MovePick and MoveGo): its confirm with the plan (the yes sends the plan's token back,
  // from nowhere else), why it can't, and how it ended.
  function cacheMove(m) {
    if (m.state === 'confirm') {
      const same = m.drive && m.fromDrive && m.drive === m.fromDrive;
      const room = (m.free != null ? sizeText(m.free) + ' free on ' + (m.drive || 'that drive') : '') +
        (m.after != null && m.after >= 0 ? ', about ' + sizeText(m.after) + ' left after the move' : '') + '.';
      dialog({
        title: 'Move the caches?',
        lead: sizeText(m.bytes) + ' in ' + plural(m.files || 0, 'file', 'files') + ' are copied from ' + (m.from || 'the cache folder') + ' to ' + (m.to || 'the new folder') +
          (m.toDefault ? ' (the default folder)' : '') + '. ' + room + (same ? ' It is the same drive, so it needs room for a second copy while it works.' : '') +
          ' The copy is checked before the old one is deleted. Play waits until the move has finished. Anything else in the old folder stays.',
        // (an earlier move's unfinished copy in that folder: deleted first, and only that)
        body: m.unfinished ? '<p class="dlg-note">An earlier move left an unfinished copy in that folder. It is deleted first.</p>' : '',
        yes: 'Move', no: 'Cancel',
        onYes: () => { moveStopAsked = false; send('moveCachesGo', { token: m.token }); },
        onNo: () => send('moveCachesCancel', { token: m.token }),
      });
      return;
    }
    if (m.state !== 'refused') moveStopAsked = false;
    if (m.state === 'refused') dialog({ title: 'Caches not moved', lead: m.words || 'The caches can’t be moved now.', yes: 'OK' });
    else if (m.state === 'failed') dialog({ title: 'Caches not moved', lead: m.words || 'The move failed. The caches are where they were.', yes: 'OK' });
    else if (m.state === 'stopped') savedSay(m.words || 'The move was stopped. The caches are where they were.');
    else if (m.state === 'done') {
      if (m.note) dialog({ title: 'Caches moved', lead: m.note, yes: 'OK' });
      else savedSay(m.words || 'Moved');
    }
  }
  // A short word on Settings' saved line (4 s), else for a screen reader only.
  function savedSay(t) {
    say(t);
    showSaved(t);
  }

  // ---------------------------------------------------------------- start

  $('#mark').innerHTML = MARK;
  $$('[data-icon]').forEach((e) => { e.outerHTML = icon(e.dataset.icon); });
  let resizeTimer = 0;
  window.addEventListener('resize', () => {
    clearTimeout(resizeTimer);
    resizeTimer = setTimeout(() => { fitPaths(document); drawLog(false); }, 120);
  });

  window.LarpSlop = {
    receive: receive,
    attachPreview: function (fn) { preview = fn; send('ready'); },
    // the extension points for the drawers
    send: send,
    state: () => S,
    drawer: drawer,
    openDrawer: openDrawer,
    closeDrawer: closeDrawer,
    openId: () => openId,
    act: (name, fn) => { ACTS[name] = fn; },
    hooks: hooks,                               // hooks.exportLog(id): the Log drawer's own export
    dialog: dialog,
    closeDialog: closeDialog,
    confirm: confirmStep,                       // 'stopGame' | 'clearPipelines' | 'clearShaders'
    importSaves: importStart,
    exportLog: exportLog,
    // (for the preview's states) the Log's filter and search, as a player sets them
    logView: {
      filter: (f) => { const b = $('.seg[data-seg="filter"] [data-value="' + f + '"]', logBox()); if (b) segPick(b); },
      search: (q) => { const i = $('[data-in="search"]', logBox()); if (i) i.value = q; L.q = q; research(); },
    },
    // (for the build's self-check) the page's capture of a key: code=name sorted by the code (each virtual key in two hex
    // digits, and the side codes), then the mouse buttons
    keyCodes: () => Object.keys(VK).map((v) => [hex2(+v), VK[v]]).concat(Object.keys(SIDE).map((c) => [c, SIDE[c]]))
      .sort((a, b) => (a[0] < b[0] ? -1 : a[0] > b[0] ? 1 : 0)).map((r) => r[0] + '=' + r[1]).join(',') + '|' + MOUSE.join(','),
    ui: { patch: patch, icon: icon, esc: esc, n: n, plural: plural, mins: mins, clockText: clockText, hhmm: hhmm, since: since, gbText: gbText,
          sizeText: sizeText, sep: SEP },
  };
  if (webview) {
    webview.addEventListener('message', (e) => receive(e.data));
    send('ready');
  }
})();
