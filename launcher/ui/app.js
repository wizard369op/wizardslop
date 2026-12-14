// LARPSLOP launcher, the window's script. Copyright (C) 2026 the LARPSLOP contributors. GPL-3.0-or-later.
// The host (larpslop.exe) sends its state as raw facts; every word the window shows is written here.
// To the host: chrome.webview.postMessage({cmd, ...}).
// From it: {type: 'state' | 'tab' | 'log' | 'exporting' | 'exported', ...}.
//
// The page: a painted scene, the stage lower left (wordmark, verdict, one figure line, actions, one line under them)
// and drawers from the right. Each drawer is a spec registered with LarpSlop.drawer(id, spec) (see "drawers" below);
// the PC check, Settings and the Log are all this file's.
(function () {
  'use strict';

  const $ = (s, r) => (r || document).querySelector(s);
  const $$ = (s, r) => Array.prototype.slice.call((r || document).querySelectorAll(s));
  const webview = window.chrome && window.chrome.webview;
  let preview = null;            // the stand-in host (preview.js), when there is no larpslop.exe
  let S = null;                  // the last state
  const app = $('#app');
  const stage = $('#stage');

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
  function joinAnd(list) {
    if (list.length < 2) return list.join('');
    return list.slice(0, -1).join(', ') + ' and ' + list[list.length - 1];
  }
  function plural(x, one, many) { return n(x) + ' ' + (x === 1 ? one : many); }
  // a length of time in a few words: 40 s, 12 min, 1 h 5 min
  function mins(s) {
    if (s == null || isNaN(s)) return '';
    s = Math.max(0, Math.round(s));
    if (s < 60) return s + ' s';
    const m = Math.round(s / 60);
    return m < 60 ? m + ' min' : Math.floor(m / 60) + ' h' + (m % 60 ? ' ' + (m % 60) + ' min' : '');
  }
  // a running clock: 4:07, 1:02:09
  function clockText(s) {
    s = Math.max(0, Math.floor(s || 0));
    const h = Math.floor(s / 3600), m = Math.floor((s % 3600) / 60), r = s % 60;
    const two = (x) => (x < 10 ? '0' : '') + x;
    return h ? h + ':' + two(m) + ':' + two(r) : m + ':' + two(r);
  }
  function hhmm(iso) {
    const d = new Date(iso);
    return isNaN(d) ? '' : d.toLocaleTimeString('en-GB', { hour: '2-digit', minute: '2-digit' });
  }
  function since(iso) { const t = Date.parse(iso); return isNaN(t) ? 0 : Math.max(0, (Date.now() - t) / 1000); }
  function gbText(gb) { return gb == null ? '' : gb >= 1000 ? (gb / 1000).toFixed(1) + ' TB' : Math.round(gb) + ' GB'; }
  // (binary units, as Explorer shows them; 0 is "0 bytes", never rounded up to 1 KB)
  function sizeText(bytes) {
    if (bytes == null || isNaN(bytes)) return '';
    bytes = Math.max(0, Number(bytes));
    if (bytes < 1024) return bytes + (bytes === 1 ? ' byte' : ' bytes');
    if (bytes < 1048576) return Math.max(1, Math.round(bytes / 1024)) + ' KB';
    if (bytes < 1073741824) return (bytes / 1048576).toFixed(1) + ' MB';
    if (bytes < 1099511627776) return (bytes / 1073741824).toFixed(1) + ' GB';
    return (bytes / 1099511627776).toFixed(2) + ' TB';
  }
  // the names Windows gives, the way people say them
  function cleanName(s) {
    return String(s || '').replace(/\((R|TM|tm|r)\)/g, '').replace(/\s+CPU\b/, '').replace(/\s*@.*$/, '')
      .replace(/\s+\d+-Core Processor/i, '').replace(/\s+with Radeon.*$/i, '').replace(/\s+Processor$/i, '').replace(/\s+/g, ' ').trim();
  }
  const noMaker = (s) => cleanName(s).replace(/^(AMD|NVIDIA|Intel)\s+/i, '');
  function osName(r) {
    const m = /^(Windows (?:10|11))\b/.exec(r.product || '');
    const base = m ? m[1] : r.product || 'Windows';
    return r.displayVersion ? base + ' ' + r.displayVersion : base;
  }

  // ================================================================ icons (own drawings, 24 grid, stroked)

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
    stack: '<ellipse cx="12" cy="6.2" rx="7" ry="2.7"/><path d="M5 6.2v5.6c0 1.5 3.1 2.7 7 2.7s7-1.2 7-2.7V6.2"/><path d="M5 11.8v5.9c0 1.5 3.1 2.7 7 2.7s7-1.2 7-2.7v-5.9"/>',
    code: '<path d="M9 7.5L4.5 12 9 16.5M15 7.5l4.5 4.5-4.5 4.5"/>',
    info: '<circle cx="12" cy="12" r="8.5"/><path d="M12 11v5.2"/><path d="M12 7.9v.1" stroke-width="2.4"/>',
    minus: '<path d="M6.5 12h11"/>',
    bang: '<path d="M12 6.5v7"/><path d="M12 17.4v.1" stroke-width="2.6"/>',
    spin: '<path d="M12 3.5a8.5 8.5 0 1 1-8.5 8.5"/>',
    stop: '<rect x="7" y="7" width="10" height="10" rx="1.5" fill="currentColor" stroke="none"/>',
    down: '<path d="M12 4.5v10.5M7.5 10.5L12 15l4.5-4.5"/><path d="M5 19.5h14"/>',
    out: '<path d="M13.5 5.5h5v5M18.5 5.5l-7.5 7.5"/><path d="M16.5 13.5v4a1.5 1.5 0 0 1-1.5 1.5H7a1.5 1.5 0 0 1-1.5-1.5V9.5A1.5 1.5 0 0 1 7 8h4"/>',
    plus: '<path d="M12 6.5v11M6.5 12h11"/>',
    chevU: '<path d="M6.5 14.5l5.5-5.5 5.5 5.5"/>',
    search: '<circle cx="10.5" cy="10.5" r="6"/><path d="M15 15l4.5 4.5"/>',
    copy: '<rect x="8.5" y="8.5" width="11" height="11" rx="2"/><path d="M15.5 8.5V6.2a1.7 1.7 0 0 0-1.7-1.7H6.2a1.7 1.7 0 0 0-1.7 1.7v7.6a1.7 1.7 0 0 0 1.7 1.7h2.3"/>',
    // the PC check's parts, one glyph each (card memory has none: it belongs to the card)
    gpu: '<path d="M3 4.5v15"/><rect x="5.6" y="6.3" width="15.4" height="10.4" rx="1.8"/><circle cx="14.6" cy="11.5" r="2.9"/><path d="M8.6 9.4v4.2"/><path d="M8.4 16.7v2.6h6v-2.6"/>',
    cpu: '<rect x="6.5" y="6.5" width="11" height="11" rx="2"/><rect x="9.7" y="9.7" width="4.6" height="4.6" rx=".8"/><path d="M9.8 3.6v2.9M14.2 3.6v2.9M9.8 17.5v2.9M14.2 17.5v2.9M3.6 9.8h2.9M3.6 14.2h2.9M17.5 9.8h2.9M17.5 14.2h2.9"/>',
    ram: '<rect x="2.8" y="6.6" width="18.4" height="9" rx="1.6"/><path d="M6.8 9.6v3M10.3 9.6v3M13.7 9.6v3M17.2 9.6v3"/><path d="M5.6 15.6v2.8M8.6 15.6v2.8M15.4 15.6v2.8M18.4 15.6v2.8"/>',
    win: '<rect x="3.2" y="4.6" width="17.6" height="14.8" rx="2.4"/><path d="M3.2 8.9h17.6"/><path d="M6.3 6.75h.01M8.7 6.75h.01" stroke-width="2.2"/>',
    drive: '<rect x="3.2" y="6.4" width="17.6" height="11.2" rx="2.4"/><path d="M3.2 12.6h17.6"/><path d="M16.8 15.1h.01" stroke-width="2.4"/>',
    pkg: '<path d="M12 3.6l7.6 4.1v8.6L12 20.4l-7.6-4.1V7.7z"/><path d="M4.6 7.8L12 11.9l7.4-4.1M12 11.9v8.4"/>',
    bus: '<path d="M4 8.8h14.4M15.6 5.9l2.9 2.9-2.9 2.9"/><path d="M20 15.2H5.6M8.4 12.3l-2.9 2.9 2.9 2.9"/>',
    page: '<path d="M6.5 3.6h7.4l3.6 3.6v13.2h-11z"/><path d="M13.6 3.6v3.9h3.9"/><path d="M9.2 12.2h5.6M9.2 15.6h5.6"/>',
    shield: '<path d="M12 3.6l6.8 2.7v5.2c0 4.2-2.8 7.4-6.8 8.9-4-1.5-6.8-4.7-6.8-8.9V6.3z"/>',
    ext: '<path d="M8.4 15.6l7.2-7.2M9.8 8.4h5.8v5.8"/>',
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

  // ================================================================ the PC check, in words

  // the tested PC and what larp measured on it (Compat.Reference); the host's state.compat.reference wins when it is there
  const REF = { card: 'AMD Radeon RX 7900 XTX', cpu: 'AMD Ryzen 7 7800X3D', ram: 32, firstStartMin: 15, driveMin: 2, driveFps: 30, driveDrawsMax: 9700,
                spinCap: 60, spinMs: 24.4, spinFps: 41 };
  const PART = { gpu: 'graphics card', cpu: 'processor', vram: 'card memory', ram: 'memory', os: 'Windows version', vcrt: 'Visual C++ runtime',
                 disk: 'free space', files: 'larp’s files', game: 'copy of the game', commit: 'page file', sac: 'Smart App Control' };
  const TRY_WORD = { gpu: 'card', cpu: 'processor', os: 'Windows version' };
  const HARD = ['gpu', 'cpu', 'ram', 'os'];                        // a fail here needs other hardware (or Windows)

  function rowsOf(c) { const R = {}; ((c && c.rows) || []).forEach((r) => { R[r.id] = r; }); return R; }
  const untried = (r) => !!r && r.status === 'ok' && (r.id === 'gpu' || r.id === 'cpu' || r.id === 'os');
  const avxOff = (r) => { const m = (r && r.missing) || []; return m.length === 1 && m[0] === 'OS-AVX'; };
  const vendorOf = (r) => (r && r.vendorId === '0x10de' ? 'NVIDIA' : r && r.vendorId === '0x8086' ? 'Intel' : '');

  // what a processor lacks, by its most known name
  const lacksName = (r) => { const m = ((r && r.missing) || []).filter((x) => x !== 'OS-AVX'); return m.indexOf('AVX2') >= 0 ? 'AVX2' : m[0] || 'instructions'; };

  // the home line's tail for a part that falls short: "<part> <state>", like every other tail
  function warnShort(r) {
    switch (r.reason) {
      case 'vram-mid': case 'vram-low': return 'only ' + r.gb + ' GB of card memory';
      case 'ram-mid': case 'ram-low': return 'only ' + r.gb + ' GB of memory';
      case 'few-threads': return 'only ' + r.threads + ' threads';
      case 'no-v3': return avxOff(r) ? 'AVX off in Windows' : 'processor lacks ' + lacksName(r);
      case 'rdna2-hang': case 'rdna4-crash': return 'a known card problem';
      case 'no-rt11': return 'no ray tracing tier 1.1';
      case 'disk-low': return 'only ' + gbText(r.freeGb) + ' free';
      case 'pagefile-small': return 'small page file';
      case 'sac-on': return 'Smart App Control on';
      case 'no-media': return 'no Media Feature Pack';
      case 'wave-other': return 'untried kind of card';
      case 'no-barriers': return 'enhanced barriers not reported';
      default: return PART[r.id] || r.id;
    }
  }
  function warnLong(r) {
    switch (r.reason) {
      case 'vram-mid': case 'vram-low': return 'its ' + r.gb + ' GB of card memory';
      case 'ram-mid': case 'ram-low': return 'its ' + r.gb + ' GB of memory';
      case 'few-threads': return 'the processor’s ' + r.threads + ' threads';
      case 'no-v3': return avxOff(r) ? 'AVX being off in Windows' : 'the processor’s missing ' + lacksName(r);
      case 'rdna2-hang': case 'rdna4-crash': return 'a known problem of these cards';
      case 'no-rt11': return 'the missing ray tracing tier 1.1';
      case 'disk-low': return 'the free space';
      case 'pagefile-small': return 'the small page file';
      case 'sac-on': return 'Smart App Control';
      case 'no-media': return 'the missing Media Feature Pack';
      case 'wave-other': return 'this kind of graphics card';
      case 'no-barriers': return 'the enhanced barriers Windows doesn’t report';
      default: return 'the ' + (PART[r.id] || r.id);
    }
  }

  // The verdict: {k, cls, word, reason (the home line's tail), title and say (the drawer's), again (a check runs)}.
  function judge(c) {
    const R = rowsOf(c);
    const checking = !c || c.state === 'checking';
    if (!c || !c.verdict) {
      if (checking) return { k: 'checking', cls: 'is-wait', word: 'Checking your PC…', R: R };
      return { k: 'none', cls: 'is-none', word: 'Not checked', reason: 'couldn’t read this PC', title: 'Couldn’t check this PC', say: 'You can still try Play.', R: R };
    }
    const rows = c.rows || [];
    const v = { k: c.verdict, R: R, again: checking };
    if (c.verdict === 'tested') {
      return Object.assign(v, { cls: 'is-ok', word: 'Tested', reason: 'same card and processor', say: 'Same graphics card and processor as the PC it was tested on.' });
    }
    if (c.verdict === 'cant') {
      const fails = rows.filter((r) => r.status === 'fail');
      const hard = fails.filter((r) => HARD.indexOf(r.id) >= 0);
      v.fails = fails;
      v.cls = 'is-bad';
      if (hard.length) {
        v.word = 'Can’t run';
        v.reason = hardShort(hard);
        v.say = hardSay(hard);
      } else {
        v.fixable = true;
        v.word = 'Can’t run yet';
        v.reason = fails.length === 1 ? '1 thing to fix' : fails.length + ' things to fix';
        v.say = fails.length === 1 ? 'Fix the thing below, then check again.' : 'Fix the ' + fails.length + ' things below, then check again.';
      }
      return v;
    }
    // The card or the processor couldn't be read (the host then says "should"): no verdict worth the name. It never
    // blocks Play.
    const lost = ['gpu', 'cpu'].filter((id) => !R[id] || R[id].status === 'unknown');
    if (lost.length) {
      return Object.assign(v, { k: 'none', cls: 'is-none', word: 'Not checked', reason: 'couldn’t read the ' + lost.map((id) => TRY_WORD[id]).join(' or '),
        title: lost.length > 1 ? 'Couldn’t check this PC' : 'Couldn’t check the ' + PART[lost[0]], say: 'You can still try Play.' });
    }
    // should: say what is untried; else what falls short; else what could not be checked
    v.cls = 'is-warn';
    v.word = 'Should run';
    const tried = rows.filter(untried);
    const warns = rows.filter((r) => r.status === 'warn');
    const unknown = rows.filter((r) => r.status === 'unknown' && !(r.id === 'vram' && R.gpu && R.gpu.status !== 'ok' && R.gpu.status !== 'tested'));
    if (tried.length) {
      const w = tried.map((r) => TRY_WORD[r.id]);
      v.say = 'It has everything the game needs, but this ' + joinAnd(w) + (tried.length > 1 ? ' haven’t' : ' hasn’t') + ' been tried yet.';
      v.reason = joinAnd(w) + ' untested';
    } else if (warns.length) {
      v.say = 'It has everything the game needs, but ' + warnLong(warns[0]) + ' may hold it back.';
      v.reason = warnShort(warns[0]);
    } else if (unknown.length) {
      const w = unknown.map((r) => PART[r.id] || r.id);
      v.say = 'It should run, but the ' + joinAnd(w) + ' couldn’t be checked.';
      v.reason = unknown.length === 1 ? w[0] + ' not checked' : 'some parts not checked';
    } else {
      v.say = 'It has everything the game needs.';
      v.reason = 'everything it needs';
    }
    return v;
  }

  // can't run, the home line's tail: "card and processor too old", "too little memory"; more than two kinds: the parts
  function hardShort(hard) {
    const old = [], other = [];
    hard.forEach((r) => {
      if (r.id === 'gpu') { if (r.reason === 'no-card') other.push('no usable card'); else old.push('card'); }
      else if (r.id === 'cpu') other.push(avxOff(r) ? 'AVX off in Windows' : 'processor lacks AVX2');
      else if (r.id === 'ram') other.push('too little memory');
      else if (r.id === 'os') { if (r.reason === 'os-32bit') other.push('32-bit Windows'); else old.push('Windows'); }
    });
    const list = (old.length ? [joinAnd(old) + ' too old'] : []).concat(other);
    if (list.length <= 2) return list.join(', ');
    const SAY = { gpu: 'card', cpu: 'processor', ram: 'memory', os: 'Windows' };
    return joinAnd(hard.map((r) => SAY[r.id])) + ' fall short';
  }

  // a processor that fails: the game's code uses AVX and AVX2 throughout
  const cpuSay = (c) => (avxOff(c) ? 'Windows has AVX turned off, and the game needs it.' : 'The processor lacks AVX2, which the game needs.');
  function hardSay(hard) {
    const has = (id) => hard.filter((r) => r.id === id)[0];
    const g = has('gpu'), c = has('cpu'), m = has('ram'), o = has('os');
    const out = [];
    if (g && g.reason === 'no-card') out.push('No graphics card the game can use was found.');
    else if (g) out.push('The graphics card is too old for the game.');
    if (c) out.push(cpuSay(c));
    if (m) out.push('This PC has too little memory.');
    if (o) out.push(o.reason === 'os-32bit' ? 'The game needs 64-bit Windows.' : 'This Windows is too old for the game.');
    return out.slice(0, 2).join(' ');
  }

  // the free space the disk row means: the cache folder's drive alone when that one is too full (freeGb adds both
  // drives when the caches are on two)
  function freeOf(r) { return r.reason === 'disk-full' && r.cacheFreeGb != null ? r.cacheFreeGb : r.freeGb; }
  // the reasons that stop the game; on a part that can't run, the only notes it keeps
  const FAIL = { 'no-card': 1, 'no-avx2': 1, 'no-sm66': 1, 'no-tier3': 1, 'no-mesh': 1, 'no-waveops': 1, 'ram-tiny': 1, 'os-old': 1, 'os-32bit': 1,
                 'vcrt-missing': 1, 'disk-full': 1, 'larp-missing': 1, 'files-missing': 1, 'game-missing': 1, 'game-version': 1, 'game-dlls': 1 };
  // the reasons that say a part works by the rules but is not the tested one
  const UNTRIED = { 'intel-emulated': 1, 'vendor-other': 1, 'rdna-untested': 1, 'wave32': 1, 'wave-other': 1, 'win10-untested': 1 };
  // a card, processor or Windows not tried yet, also when it falls short as well (its row then shows the worse status)
  const notTried = (r) => !!r && (r.status === 'ok' || r.status === 'warn') && (r.id === 'gpu' || r.id === 'cpu' || r.id === 'os') &&
    (r.status === 'ok' || (r.reasons || []).some((x) => UNTRIED[x]) || (r.id === 'cpu' && !/7800X3D/i.test(r.name || '')));
  // the warnings that cost speed (the others may get in the game's way)
  const SLOW = { 'vram-mid': 1, 'vram-low': 1, 'ram-mid': 1, 'ram-low': 1, 'few-threads': 1 };
  // well under the tested PC's card memory or memory: the Series S's lighter settings ask less of both (a card with
  // 12 GB or more, or a PC with 24 GB, is not sent to them); whether the game runs as one (Settings, Display)
  const LIGHTER = { 'vram-low': 1, 'ram-low': 1 };
  const seriesS = (s) => !!(s && s.settings && s.settings.console === 'series-s');

  // ---------------------------------------------------------------- "Your PC": the parts, in words

  // The parts in one fixed order (a status never moves a row): [row id, part glyph, label]. Card memory has no glyph:
  // it belongs to the card (its size beside the name, or a sub-row under it when it falls short). Then the rows the
  // host adds, each only when it has something to say.
  const PARTS = [
    ['gpu', 'gpu', 'Graphics card'], ['vram', null, 'Card memory'], ['cpu', 'cpu', 'Processor'], ['ram', 'ram', 'Memory'],
    ['os', 'win', 'Windows'], ['disk', 'drive', 'Free space'],
    ['vcrt', 'pkg', 'Runtime'], ['files', 'folder', 'larp’s files'], ['commit', 'page', 'Page file'], ['sac', 'shield', 'Smart App Control'],
    ['game', 'disc', 'Your copy'],
  ];
  const MAIN = { gpu: 1, vram: 1, cpu: 1, ram: 1, os: 1, disk: 1 };

  // a row's status on the page: tested, ok (fine), new (works by the rules, not tried yet), warn, bad, unk
  function stOf(r) {
    switch (r.status) {
      case 'fail': return 'bad';
      case 'warn': return 'warn';
      case 'unknown': return 'unk';
      case 'tested': return 'tested';
      default: return r.id === 'gpu' || r.id === 'cpu' || r.id === 'os' ? 'new' : 'ok';
    }
  }

  // the status word beside the glyph (none for a fine part: the glyph says it)
  function tagOf(r, st) {
    if (st === 'new') return 'Not tried yet';
    if (st === 'unk') return 'Couldn’t check';
    if (st === 'bad') {
      switch (r.reason) {
        case 'no-card': return 'Not usable';
        case 'no-avx2': return avxOff(r) ? 'AVX off' : 'Lacks AVX2';
        case 'ram-tiny': return 'Too little';
        case 'os-32bit': return '32-bit';
        case 'vcrt-missing': case 'larp-missing': case 'files-missing': return 'Missing';
        case 'disk-full': return 'Full';
        case 'game-missing': return 'Not found';
        case 'game-dlls': return 'Incomplete';
        case 'game-version': return 'Other version';
        default: return 'Too old';
      }
    }
    if (st === 'warn') {
      switch (r.reason) {
        case 'no-v3': return avxOff(r) ? 'AVX off' : 'Lacks ' + lacksName(r);
        case 'rdna2-hang': case 'rdna4-crash': return 'Known problem';
        case 'no-rt11': return 'No ray tracing';
        case 'pagefile-small': return 'Small';
        case 'sac-on': return 'May block it';
        case 'no-media': return 'Missing';
        case 'few-threads': return 'Few threads';
        case 'wave-other': return 'Missing effects';
        case 'no-barriers': return 'May not start';
        case 'vram-mid': case 'vram-low': case 'ram-mid': case 'ram-low': case 'disk-low': return 'Low';
        default: return 'Falls short';
      }
    }
    return '';
  }

  // the cache folder's drive letter, when the free space is that one drive's
  function driveOf(r, s) {
    // (the shown path starts %LOCALAPPDATA% for the default folder: the host sends its drive)
    const m = /^([A-Za-z]):/.exec((s.paths && (s.paths.cacheDrive || s.paths.cache)) || '');
    return m && (r.sameDrive === true || r.localFreeGb == null || r.reason === 'disk-full') ? m[1].toUpperCase() + ':' : '';
  }

  // what this PC has, in the value column
  function valueOf(id, r, s) {
    switch (id) {
      case 'gpu': return r.name ? cleanName(r.name) : r.status === 'fail' ? 'None found' : '';
      case 'cpu': return cleanName(r.name).replace(/^\d+(?:st|nd|rd|th) Gen\s+/i, '');      // (13th Gen Intel Core i5: Intel Core i5)
      case 'vram': case 'ram': return r.gb != null ? r.gb + ' GB' : '';
      case 'os': return r.product || r.displayVersion ? osName(r) : '';
      case 'disk': { const f = freeOf(r), d = driveOf(r, s); return f != null ? gbText(f) + (d ? ' on ' + d : '') : ''; }
      case 'vcrt': return 'Microsoft Visual C++';
      case 'files': return r.reason === 'larp-missing' ? 'larp.exe' : joinAnd(r.missing || []);
      case 'commit': return 'Fixed size';
      case 'sac': return 'On';
      case 'game': { const g = s.game || {}; if (r.reason === 'game-missing') return ''; return g.version ? 'Version ' + g.version : g.dir ? String(g.dir).split(/[\\/]/).filter(Boolean).pop() : ''; }
      default: return '';
    }
  }
  // the short form on the shared line of fine parts
  function fineOf(id, r, s) {
    if (id === 'ram') return r.gb + ' GB memory';
    if (id === 'disk') { const d = driveOf(r, s); return gbText(freeOf(r)) + ' free' + (d ? ' on ' + d : ''); }
    return valueOf(id, r, s);
  }

  // One note per reason, in the player's words: a string (one line per fact when an array), {t, then} where `then`
  // (what it means for play) is left out on a PC that can't run, or {t, act: [action, label, aria, glyph]} for a fix.
  const DX12U_NEED = 'It needs a <span class="nw">DirectX 12 Ultimate</span> card: <span class="nw">Radeon RX 6000</span>, ' +
    '<span class="nw">GeForce RTX 20</span>, <span class="nw">Intel Arc</span> or newer.';
  function noteOf(reason, r, R) {
    switch (reason) {
      case 'rdna-untested': return 'It’s an AMD card like the tested one.';
      case 'wave32': { const v = vendorOf(r); return 'On ' + (v ? v + ' cards' : 'this kind of card') + ' a few effects may be missing.'; }
      case 'wave-other': return 'A few effects will likely be missing on this card.';
      case 'rdna2-hang': return ['GPU hangs are reported on some <span class="nw">RX 6000</span> cards. LARPSLOP’s fixes for them are on by default, but not every card is confirmed yet.',
        'If the game stops with “the card hung”, play once with crash data and export the report.'];
      case 'rdna4-crash': return ['A driver crash before the menu was reported on <span class="nw">RX 9000</span> cards. LARPSLOP carries fixes for it, not yet confirmed by a player.',
        'If it still crashes, export the report from the Log.'];
      case 'no-rt11': return 'It lacks DirectX ray tracing tier 1.1, so larp turns the game’s ray tracing off.';
      case 'sm-unknown': return 'Its shader model can’t be read here: this Windows’ own DirectX 12 knows 6.5 at most. The newer one larp brings reads it when the game starts.';
      case 'barriers-unknown': return 'Whether it has DirectX 12 enhanced barriers, which larp needs, can’t be read here: this Windows’ DirectX 12 is older than the one larp brings.';
      case 'two-cards': return 'This PC also has ' + esc(joinAnd(r.others || [])) + '. larp uses the card Windows lists first; to choose it, add larp.exe in Windows’ Settings, System, Display, Graphics.';
      case 'no-card': return [DX12U_NEED, 'Install or update the graphics driver first.'];
      case 'no-sm66': case 'no-tier3': case 'no-mesh': case 'no-waveops':
        // (on Windows before 2004 the card may be fine: Windows' own DirectX 12 answers the shader model here)
        return r.oldWindows ? [DX12U_NEED, 'If the card is newer than that, update Windows and the graphics driver.'] : DX12U_NEED;
      case 'no-barriers': return ['Windows’ own DirectX 12 says it lacks enhanced barriers, which larp needs. The newer DirectX 12 larp brings may still find them; if not, the game won’t start.', 'Updating the graphics driver may add them.'];
      case 'intel-emulated': return 'A few of the game’s instructions are AMD-only and take a slower path on Intel.';
      case 'vendor-other': return 'It’s neither AMD nor Intel.';
      case 'few-threads': return { t: 'Has ' + r.threads + ' threads; the game was made for 14', then: ', so it may run slower.' };
      case 'no-avx2':
        if (avxOff(r)) return 'Windows has AVX turned off. The game’s code uses AVX and AVX2 throughout, so it stops at once.';
        return 'It lacks AVX2, which the game’s code uses throughout: it stops at once. Every <span class="nw">Intel Core</span> from 4th gen on and every ' +
          '<span class="nw">AMD Ryzen</span> has it.';
      case 'no-v3': {
        if (avxOff(r)) return 'Windows has AVX turned off. The processor the game was made for has it; if the game uses it, it stops at once.';
        const names = ((r && r.missing) || []).filter((x) => x !== 'OS-AVX');
        const say = names.indexOf('AVX2') >= 0 ? ['AVX2'] : names;
        const it = say.length > 1 ? 'them' : 'it';
        return 'It lacks ' + esc(joinAnd(say)) + ', which the processor the game was made for has; if the game uses ' + it + ', it stops at once. Every ' +
          '<span class="nw">Intel Core</span> from 4th gen on and every <span class="nw">AMD Ryzen</span> has ' + it + '.';
      }
      case 'vram-mid': return { t: 'Less than the tested card’s 24 GB. How much the game needs isn’t measured', then: ', so it may stutter.' };
      case 'vram-low': {
        const td = ((S && S.controls && S.controls.picture) || {}).texture_detail;
        if (td && td !== 'default' && td !== 'full') return 'Well under the tested card’s 24 GB. Texture detail is lowered (Settings, Display) to save card memory.';
        return { t: 'Well under the tested card’s 24 GB. If the game stutters, lower the texture detail: it saves much of the card’s memory.',
          act: ['lowerTextures', 'Lower texture detail', 'Lower the texture detail one level (Settings, Display)'] };
      }
      case 'ram-mid': return { t: 'A little under the tested PC’s 32 GB.', then: ' It may stutter.' };
      case 'ram-low': return { t: 'Well under the tested PC’s 32 GB.', then: ' It may stutter, or run out of memory.' };
      case 'ram-tiny': return 'The game is made for 13.5 GB of memory, more than this PC has.';
      case 'win10-untested': return 'Tested on Windows 11 only.';
      case 'no-media': return 'The Media Feature Pack is missing, and the game plays its videos with it: it may stop there. Add it in Settings, Apps, Optional features.';
      case 'os-old': return 'The game needs Windows 10 version 1909 or newer.';
      case 'os-32bit': return 'The game needs 64-bit Windows.';
      case 'vcrt-missing': return { t: 'The game can’t start without it.', act: ['vcredist', 'Get it', 'Get the Visual C++ runtime from Microsoft (opens the browser)', 'ext'] };
      case 'disk-low': { const g = (S && S.settings && S.settings.dstorageGb) || '256'; return { t: 'larp keeps what the game streams in the cache folder, up to ' + g + ' GB, so it grows as you play. Free some space' + (g === '256' ? ', or lower the stream cache limit in Settings, Caches.' : '.'), act: ['pickCache', 'Use another drive'] }; }
      case 'disk-full': return { t: 'On the tested PC the first start left about 12 GB in the cache folder. Free some space.', act: ['pickCache', 'Use another drive'] };
      case 'larp-missing': return 'larp.exe isn’t next to LARPSLOP. Unpack the whole zip again.';
      case 'files-missing': return ['larp.exe needs these beside it: ' + esc(joinAnd(r.missing || [])) + '.', 'Unpack the whole zip again.'];
      case 'pagefile-small': return 'The game takes a lot of memory, page file included. Let Windows manage the page file size.';
      case 'sac-on': return 'It may block the game, which isn’t signed. Not tried yet.';
      case 'game-missing': return { t: 'Choose the folder again.', act: ['pickGame', 'Choose folder'] };
      case 'game-dlls': return 'Some of the game’s files are missing. Copy the whole folder again.';
      case 'game-version': return 'This copy is a different version from the one LARPSLOP runs.';
      default: return null;
    }
  }

  // "Your PC" for the drawer: {rows, fine}. rows: {id, ic, k, v, x, st, tag, sub, lines[], act}; fine: the short forms
  // of the parts with nothing to say. The card and the processor always get a row (the verdict is about them); the
  // other parts only when they are not fine. `cant`: the PC can't run it whatever is fixed (no consequences, no fixes).
  function pcRows(s, cant) {
    const R = rowsOf(s.compat), g = R.gpu, vr = R.vram;
    // card memory: its own row when it falls short, unless the card itself blocks the game (a new card brings its own)
    const vramRow = !!(vr && vr.status === 'warn' && !(g && g.status === 'fail'));
    const rows = [], fine = [];
    PARTS.forEach((P) => {
      const id = P[0], r = R[id];
      if (!r || (id === 'vram' && !vramRow)) return;
      const st = stOf(r);
      if ((st === 'ok' || st === 'tested') && id !== 'gpu' && id !== 'cpu') {
        if (MAIN[id] && fineOf(id, r, s)) fine.push(fineOf(id, r, s));
        return;
      }
      const row = { id: id, ic: P[1], k: P[2], v: valueOf(id, r, s), st: st, tag: tagOf(r, st), sub: id === 'vram', lines: [], act: null };
      if (id === 'gpu' && !vramRow && vr && vr.gb != null) row.x = vr.gb + ' GB';
      const seen = {};
      (r.reasons || []).forEach((rs) => {
        // a part that stops the game says only why (not "may run slower" too), and which card larp takes
        if (st === 'bad' && !FAIL[rs] && rs !== 'two-cards') return;
        const t = noteOf(rs, r, R);
        if (!t) return;
        let lines;
        if (typeof t === 'string') lines = [t];
        else if (Array.isArray(t)) lines = t;
        else {
          // the consequence goes on a PC that can't run: nothing to expect of it
          lines = [t.then ? (cant ? (/[.!?]$/.test(t.t) ? t.t : t.t + '.') : t.t + t.then) : t.t];
          if (t.act && !cant && !row.act) row.act = t.act;
        }
        lines.forEach((l) => { if (!seen[l]) { seen[l] = 1; row.lines.push(l); } });
      });
      // short of card memory or memory: the Series S's lighter settings (Settings, Display) are one press away
      if (!cant && (r.reasons || []).some((rs) => LIGHTER[rs])) {
        if (seriesS(s)) row.lines.push('The game runs as a Series S, with its lighter settings.');
        else if (!row.act && !(s.settings || {}).seriesSBlocked) row.act = ['seriesS', 'Use Series S', 'Run the game as a Series S, with its lighter settings: less detail and less memory'];
      }
      // an AMD processor of another model: nothing to warn of, but it is not the tested one
      if (id === 'cpu' && st === 'new' && !(r.reasons || []).length) row.lines.push('It’s an AMD processor like the tested one.');
      rows.push(row);
    });
    return { rows: rows, fine: fine };
  }

  // can't run, on the home screen: "<part> · <why>", the fix as a button where there is one
  function blockers(v) {
    return (v.fails || []).map((r) => {
      switch (r.id) {
        case 'gpu': return { name: noMaker(r.name) || 'Graphics card', why: r.reason === 'no-card' ? (r.name ? 'no DirectX 12' : 'none found') : 'too old' };
        case 'ram': return { name: r.gb + ' GB of memory', why: 'too little' };
        case 'os': return { name: osName(r), why: r.reason === 'os-32bit' ? 'needs 64-bit' : 'too old' };
        case 'vcrt': return { name: 'Visual C++ runtime', why: 'missing', act: ['vcredist', 'Get it'] };
        case 'disk': return { name: gbText(freeOf(r)) + ' free', why: 'too little room', act: ['pickCache', 'Use another drive'] };
        case 'files': return { name: 'larp’s files', why: 'missing' };
        case 'game': return { name: 'Your copy', why: r.reason === 'game-version' ? 'a different version' : r.reason === 'game-dlls' ? 'files missing' : 'not found',
                              act: r.reason === 'game-missing' ? ['pickGame', 'Choose folder'] : null };
        default: return { name: PART[r.id] || r.id, why: 'a problem' };
      }
    });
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

  const CAUSE = {
    'cpu': 'This processor lacks instructions the game needs.',
    'vcrt': 'A part the game needs is missing, most likely the Visual C++ runtime.',
    'os': 'This Windows, or its Visual C++ runtime, is too old for the game.',
    'gpu-removed': 'The graphics card stopped responding to the game.',
    'commit': 'Windows ran out of memory. Let Windows manage the page file size.',
    'version': 'This copy is a different version from the one LARPSLOP runs.',
    'files': 'larp.exe couldn’t read its shader-replace folder. Unpack the whole zip again.',
    'driver': 'The graphics driver crashed. Updating it may help.',
    'title': 'The game’s own code crashed. Export the log and send it.',
    'self': 'larp.exe hit a bug. Export the log and send it.',
    'panic': 'larp.exe stopped on a bug of its own. Export the log and send it.',
    'abort': 'larp.exe stopped on an internal error. Export the log and send it.',
    'oldgpu': 'The graphics card or its driver lacks DirectX 12 enhanced barriers, which larp needs. Updating the driver may help.',
    'nodevice': 'No DirectX 12 device could be made. The D3D12 folder beside larp.exe may be missing, or the card or its driver too old.',
    'nomesh': 'The graphics card can’t draw parts of the game (no mesh shaders at shader model 6.6).',
  };
  const REMOVED = { '0x887A0006': 'the card hung', '0x887A0007': 'the card was reset', '0x887A0020': 'a driver error', '0x887A0005': 'the card was removed' };
  // Windows' exit codes, 101 for a panic in larp.exe, 3 for its host abort
  const CODES = {
    '0xC0000005': 'an access violation', '0xC00000FD': 'a stack overflow', '0xC0000409': 'a failed security check', '0x80000003': 'a breakpoint',
    '0xC000001D': 'an illegal instruction', '0xC0000374': 'heap corruption', '0xE06D7363': 'an unhandled C++ exception', '101': 'a panic in larp.exe', '3': 'an abort',
  };
  const codeText = (code) => 'code ' + code + (CODES[code] ? ', ' + CODES[code] : '');
  // the card's memory at its most in a session, and against the budget the system gave the game only as larp's lines
  // said the two at the same moment (cardSamples, cardOverSamples, cardOverMb): the peak and the lowest budget come
  // from different moments, so their difference is no overage; '' when not known
  const memGb = (mb) => (Math.round(mb / 102.4) / 10).toFixed(1) + ' GB';
  const memSize = (mb) => (mb < 1024 ? Math.round(mb) + ' MB' : memGb(mb));
  function cardMemText(st) {
    if (!st || st.cardMbPeak == null) return '';
    const peak = 'Card memory up to ' + memGb(st.cardMbPeak);
    if (st.cardSamples > 0) {
      const over = st.cardOverSamples || 0;
      return peak + (over > 0 ? ', over its budget at that moment by up to ' + memSize(st.cardOverMb || 0) + ' (' + over + ' of ' + plural(st.cardSamples, 'sample', 'samples') + ')'
                              : ', within its budget in ' + (st.cardSamples === 1 ? 'the one sample' : 'all ' + n(st.cardSamples) + ' samples'));
    }
    return peak + (st.cardBudgetMb != null ? ' (lowest budget ' + memGb(st.cardBudgetMb) + '; whether it went over wasn’t recorded)' : '');
  }

  // a session that just ended badly (this launcher's run), until Play is pressed again
  let endedSeen = '';
  function trouble(s) {
    const x = s.lastSession;
    if (!x || !x.at || x.at === endedSeen || s.busy) return null;
    return /^(crashed|failed|norelease|nofiles|larptree)$/.test(x.how || '') ? x : null;
  }
  // a stopped card or a crashed driver, on a run without the crash data (LARP_D3D12_DRED): worth one more run with it
  const wantsDred = (x) => !!(x && x.cause && (x.cause.id === 'gpu-removed' || x.cause.id === 'driver') && !x.dred);
  function troubleWords(x) {
    const c = x.cause, det = [];
    let say;
    if (x.how === 'norelease') say = 'larp.exe isn’t next to LARPSLOP. Unpack the whole zip again.';
    else if (x.how === 'nofiles') {
      say = 'Files larp.exe needs aren’t next to it.';
      det.push('Missing: ' + joinAnd(x.missing || []), 'Unpack the whole zip again.');
    } else if (x.how === 'larptree') {
      say = 'The cache folder is inside larp’s source folder, where larp.exe writes nothing.';
      det.push('Choose another in Settings, Game.');
    } else if (x.how === 'failed') { say = 'The game didn’t start.'; det.push(x.log ? 'The log says why.' : String(x.text || '')); }
    else if (c && c.id === 'error') say = 'larp.exe stopped: ' + String(c.line || 'an error').replace(/^\s*Error:\s*/i, '');
    else if (c && CAUSE[c.id]) say = CAUSE[c.id];
    else say = 'The game stopped with an error.';
    if (x.how === 'crashed') {
      if (x.seconds >= 10) det.push('After ' + mins(x.seconds));
      if (c && c.id === 'gpu-removed' && c.reason) det.push(c.reason + (REMOVED[c.reason] ? ', ' + REMOVED[c.reason] : ''));
      else if (c && c.module && c.id !== 'title') det.push('in ' + c.module);      // (the title's own module name means nothing)
      else if (!c && x.code) det.push(codeText(x.code));
      if (c && c.where) det.push('Card was in: ' + c.where);                       // (the crash data's markers, larp's "card was in")
      if (c && (c.id === 'gpu-removed' || c.id === 'driver') && cardMemText(x.stats)) det.push(cardMemText(x.stats));
    }
    return { say: say, det: det, clamp: !!(c && c.id === 'error') };
  }

  // ================================================================ the stage

  // A slot's HTML is replaced only when it changed; the focus stays on the same control (by data-key or data-act).
  function patch(el, html) {
    if (el.__html === html) return false;
    const a = document.activeElement;
    const had = a && a !== document.body && el.contains(a);
    const key = had ? a.getAttribute('data-key') || a.getAttribute('data-act') : null;
    el.innerHTML = html;
    el.__html = html;
    if (had) {
      const f = (key && (el.querySelector('[data-key="' + key + '"]') || el.querySelector('[data-act="' + key + '"]'))) ||
                el.querySelector('button:not([disabled]), [tabindex="0"]');
      if (f) f.focus({ preventScroll: true });
    }
    return true;
  }

  function verdictHTML(v) {
    if (v.k === 'checking') {
      return '<button class="verdict is-none" type="button" data-act="drawer" data-drawer="pc" data-key="verdict" aria-label="Checking your PC. Open PC check">' +
        icon('spin', 'spin') + '<b>Checking your PC…</b></button>';
    }
    const lead = v.again ? icon('spin', 'spin') : '<span class="dot"></span>';
    return '<button class="verdict ' + v.cls + '" type="button" data-act="drawer" data-drawer="pc" data-key="verdict" aria-label="' +
      esc(v.word + ', ' + v.reason + '. Open PC check') + '">' + lead + '<b>' + esc(v.word) + '</b><span class="tail">' + SEP + esc(v.reason) + '</span>' +
      icon('chevR', 'go') + '</button>';
  }

  function sessionLine(s) {
    const x = lastGame(s);
    // (larp's own figure on the tested PC: a 2-minute drive averaged 30 fps)
    if (!x) return '<p class="figure"><span class="k">Tested PC</span><span class="n">30 fps</span> on average on a 2-minute drive</p>';
    // (the line opens that session's log; its id: the session list's, or the run that just ended)
    const id = x.id || x.log || '';
    const wrap = (inner, words) => id
      ? '<p class="figure"><button class="figure-btn" type="button" data-act="openLog" data-id="' + esc(id) + '" data-key="last-session" title="Open this session’s log"' +
        ' aria-label="' + esc('Last session, ' + words + '. Open its log') + '"><span class="k">Last session</span>' + inner + icon('chevR', 'go') + '</button></p>'
      : '<p class="figure"><span class="k">Last session</span>' + inner + '</p>';
    if (x.how === 'failed') return wrap('didn’t start', 'didn’t start');
    const parts = ['<span class="n">' + mins(x.seconds) + '</span>'], said = [mins(x.seconds)];
    if (x.stats) { parts.push('<span><span class="n">' + fps(x.stats.fpsAvg) + ' fps</span> on average</span>'); said.push(fps(x.stats.fpsAvg) + ' fps on average'); }
    const end = { closed: 'closed normally', stopped: 'you stopped it', crashed: 'ended with an error', unknown: 'end not recorded' }[x.how];
    if (end) { parts.push(end); said.push(end); }
    return wrap(parts.join(SEP), said.join(', '));
  }

  function effectiveUpscaler(s) {
    const set = s.settings || {}, raw = ((set.pictureExtra || {}).upscaler || '').split('=')[1] || '';
    const pick = ({ 0: 'off', 1: 'dlss', 2: 'fsr', 3: 'xess' })[raw] || raw.toLowerCase();
    return /^(off|dlss|fsr|xess)$/.test(pick) ? pick : ((s.controls || {}).picture || {}).upscaler || 'default';
  }
  function cacheLine(s) {
    const g = s.game || {}, c = s.caches || {};
    // (the game copy's version, said as the copy's: LARPSLOP's own is in Settings, About)
    const ver = 'Your copy' + (g.version ? ' <span class="n">' + esc(g.version) + '</span>' : '');
    const t = c.kept ? '' : 'the first start compiles pipelines, about <span class="n">15 min</span>';
    const set = s.settings || {}, choice = effectiveUpscaler(s);
    const size = set.resolutionExtra || set.resolution || 'Game resolution';
    const fsr = set.fsrVersionExtra || set.fsrVersion;
    const useFsr = choice === 'fsr' || (choice === 'default' && !(set.upscalers || {}).dlss && (set.upscalers || {}).fsr);
    const up = useFsr && fsr && fsr !== 'auto' ? 'FSR ' + esc(fsr) + ' requested' :
      { dlss: 'DLSS', fsr: 'FSR', xess: 'XeSS', off: 'Upscaling off' }[choice] || 'Auto upscaling';
    const rate = (set.frameRateExtra || set.frameRate || '30') + ' fps cap';
    return '<p><button type="button" class="play-settings" data-act="displaySettings" title="Open Display settings">' +
      esc(size.replace(/(\d)x(\d)/, '$1 × $2')) + SEP + up + SEP + rate + '</button>' +
      (!s.firstStart && !s.busy && !playWhy(s) ? SEP + '<button class="play-settings" type="button" data-act="playSafe" title="Play once without troubleshooting overrides">Safe launch</button>' : '') +
      '<br>' + ver + (t ? SEP + t : '') + '</p>';
  }

  // under the bar while pipelines compile (no time left: the early pace says nothing about the rest)
  const COMPILE_NOTE = 'Compiling can be slow at first, then speeds up. The pipelines are kept, so later starts take seconds.';

  // the first start's one choice, kept until the folder is accepted
  let wantShortcut = true;
  function shortcutOpt() {
    return '<label class="opt"><button class="tog sm" type="button" role="switch" data-act="shortcut-choice" aria-checked="' + wantShortcut + '"><i></i></button>Add a desktop shortcut</label>';
  }

  // what the game is doing on its way to its menu, in one line under the verdict
  function compileLine(b) {
    const N = (x) => '<span class="n">' + n(x) + '</span>';
    const c = b.compile;
    if (!c) return 'The game opens in its own window in a few seconds.';
    return N(c.made) + ' of ' + N(c.of) + ' pipelines compiled' + SEP + 'kept for next time';
  }
  // a pipeline the driver takes long over (larp says so after a while), and one larp stopped waiting for (after 2 min)
  function slowNote(b) {
    const c = b.compile;
    if (!c || !(c.slow > 0 || c.letGo > 0)) return '';
    const t = c.letGo > 0
      ? plural(c.letGo, 'pipeline', 'pipelines') + ' took the driver too long and ' + (c.letGo > 1 ? 'were' : 'was') + ' let go: the game goes on without ' + (c.letGo > 1 ? 'them' : 'it') +
        ', and a few things may be missing until ' + (c.letGo > 1 ? 'they are' : 'it is') + ' made.'
      : plural(c.slow, 'pipeline is', 'pipelines are') + ' taking the driver unusually long. The game stops waiting for ' + (c.slow > 1 ? 'them' : 'it') + ' after 2 minutes.';
    return '<p class="snote stage-note">' + icon('info') + '<span>' + esc(t) + '</span></p>';
  }

  function slab(label, ic, act, why) {
    const dis = why ? ' aria-disabled="true" aria-describedby="tip-play"' : '';
    const tip = why ? '<span class="tip" role="tooltip" id="tip-play">' + esc(why) + '</span>' : '';
    return '<button class="play" type="button" data-act="' + act + '"' + dis + '>' + icon(ic) + esc(label) + tip + '</button>';
  }

  // the caches' move (busy stage 'moving': step checking | copying | saving | removing, done and of in bytes), as HTML
  function moveText(b) {
    const pct = b && b.of > 0 ? Math.min(100, Math.floor((100 * (b.done || 0)) / b.of)) : 0;
    switch (b && b.step) {
      case 'copying': return 'Moving the caches' + SEP + pct + ' %';
      case 'saving': return 'Moving the caches' + SEP + 'saving the new folder';
      case 'removing': return 'Moving the caches' + SEP + 'deleting the old copy';
      default: return 'Moving the caches' + SEP + 'checking';
    }
  }

  function playWhy(s) {
    if (!s.release) return 'larp.exe is missing';
    if (s.update && s.update.applying) return 'LARPSLOP is updating';
    if (s.busy && s.busy.stage === 'clearing') return 'Clearing the ' + s.busy.what;
    if (s.busy && s.busy.stage === 'moving') return 'The caches are being moved';
    if (s.save && s.save.importing) return 'Saves are being imported';
    if (s.save && s.save.backingUp) return 'Saves are being backed up';
    return '';
  }

  // the bar, and Stop (the game runs from Play on)
  function prepActions() {
    const lab = '<span class="what">' + icon('spin', 'spin') + '<span data-m="what"></span></span><span class="num" data-m="num"></span>';
    return '<div class="prep" id="meter" role="progressbar" aria-valuemin="0" aria-valuemax="100"><div class="lab">' + lab +
      '</div><div class="sweep"></div><div class="lab ink" aria-hidden="true">' + lab + '</div></div>' +
      '<button class="btn tall" type="button" data-act="stopGame">' + icon('stop') + 'Stop</button>';
  }

  function renderStage(s) {
    const v = judge(s.compat);
    const b = s.busy, st = b && b.stage;
    const g = s.game || {};
    const prep = st === 'starting' || st === 'compiling';
    // (a batch the game compiles while it runs shows on the same bar)
    const bar = prep || (st === 'running' && !!b.compile);
    const t = trouble(s);
    let figure, actions, below;

    if (st === 'running') {
      const copy = '<p>' + (b.safe ? 'Safe launch' + SEP : '') + (g.version ? 'Your copy <span class="n">' + esc(g.version) + '</span>' + SEP : '') +
        'started ' + hhmm(b.since) + (b.fsr ? SEP + esc(b.fsr) : '') + '</p>';
      if (b.compile) {
        figure = '<p class="figure">' + compileLine(b) + '</p>' + slowNote(b);
        actions = prepActions();
        below = '<p>' + esc(COMPILE_NOTE) + '</p>';
      } else {
        figure = '<p class="figure">The game runs in its own window.</p>';
        actions = '<div class="play is-on" role="status"><span class="live-dot" aria-hidden="true"></span>Playing' + SEP + '<span class="clock" data-clock="run">' +
          clockText(since(b.since)) + '</span></div><button class="btn tall" type="button" data-act="stopGame">' + icon('stop') + 'Stop</button>';
        below = copy;
      }
    } else if (prep) {
      figure = '<p class="figure">' + compileLine(b) + '</p>' + slowNote(b);
      actions = prepActions();
      below = b.compile || b.first ? '<p>' + esc(COMPILE_NOTE) + '</p>' : g.version ? '<p>Your copy <span class="n">' + esc(g.version) + '</span></p>' : '';
    } else if (t) {
      const w = troubleWords(t);
      figure = '<div class="cause" role="alert">' + icon('x') + '<p class="say' + (w.clamp ? ' clamp' : '') + '">' + esc(w.say) + '</p>' +
        (w.det.length ? '<p class="det">' + w.det.map(esc).join(SEP) + '</p>' : '') +
        ((t.how === 'crashed' || t.how === 'failed') ? '<p class="cause-more"><button class="btn sm quiet" type="button" data-act="crashDetails" data-key="crash-details"' +
          ' data-id="' + esc(t.log || '') + '">' + icon('chevR') + '<span>What happened and what to try</span></button></p>' : '') + '</div>';
      // a cause with its own fix: the fix takes the slab (Play again would end the same way), Play steps aside
      if (t.cause && t.cause.id === 'vcrt') {
        actions = slab('Get the runtime', 'out', 'vcredist', '') +
          '<button class="btn tall" type="button" data-act="play"' + (playWhy(s) ? ' aria-disabled="true"' : '') + '>' + icon('play') + 'Play</button>';
      } else {
        actions = slab('Play', 'play', 'play', playWhy(s));
        if (t.how === 'failed') {
          if (t.log) actions += '<button class="btn tall" type="button" data-act="openLog" data-id="' + esc(t.log) + '">' + icon('log') + 'Open log</button>';
        } else if (t.log) {
          // a card or driver that stopped, without the crash data: one more run with it says where (DRED, for a report)
          if (wantsDred(t)) actions += '<button class="btn tall" type="button" data-act="playDred"' + (playWhy(s) ? ' aria-disabled="true"' : '') +
            ' title="Plays once more with the graphics card’s crash data on (a little slower). If it stops again, Export log has where it stopped.">' +
            icon('play') + 'Play with crash data</button>';
          actions += '<button class="btn tall" type="button" data-act="export" data-id="' + esc(t.log) + '">' + icon('down') + 'Export log</button>';
        }
      }
      below = g.set ? cacheLine(s) : '';
    } else if (v.k === 'cant') {
      const L = blockers(v);
      figure = '<ul class="blockers">' + L.map((x) => '<li>' + icon('x') + '<span><b>' + esc(x.name) + '</b>' + SEP + '<span class="why">' + esc(x.why) + '</span></span>' +
        (x.act ? '<button class="btn sm" type="button" data-act="' + x.act[0] + '">' + esc(x.act[1]) + '</button>' : '') + '</li>').join('') + '</ul>';
      const busy = s.compat && s.compat.state === 'checking';
      actions = '<button class="btn tall" type="button" data-act="recheck"' + (busy ? ' aria-disabled="true"' : '') + '>' +
        icon(busy ? 'spin' : 'refresh', busy ? 'spin' : '') + (busy ? 'Checking…' : 'Check again') + '</button>' +
        '<button class="btn tall quiet" type="button" data-act="play">Try anyway</button>';
      below = s.firstStart ? shortcutOpt() : '';
    } else if (s.firstStart && !g.set) {
      figure = s.setupError
        ? '<p class="figure is-error" role="alert">' + icon('x') + esc(setupWords(s.setupError)) + '</p>'
        : '<p class="figure">LARPSLOP runs your own Xbox Series X copy. No game files come with it.</p>';
      actions = slab('Choose game folder', 'folder', 'pickGame', '');
      below = shortcutOpt();
    } else {
      if (!s.release) figure = '<p class="figure is-error" role="alert">' + icon('x') + 'larp.exe isn’t next to LARPSLOP. Unpack the whole zip again.</p>';
      else if (s.firstStart && s.setupError) figure = '<p class="figure is-error" role="alert">' + icon('x') + esc(setupWords(s.setupError)) + '</p>';
      else if (s.firstStart) figure = '<p class="figure">Found your copy' + (g.version ? ', version <span class="n">' + esc(g.version) + '</span>' : '') + '.</p>';
      else figure = sessionLine(s);
      if (st === 'clearing') actions = '<div class="play is-on" role="status">' + icon('spin', 'spin') + 'Clearing ' + esc(b.what) + '…</div>';
      else if (st === 'moving') actions = '<div class="play is-on" role="status">' + icon('spin', 'spin') + moveText(b) + '</div>';
      else actions = slab('Play', 'play', 'play', playWhy(s));
      // (the game an earlier launcher ran, offered: another can be chosen before it is kept)
      if (s.firstStart && g.offered && st !== 'clearing' && st !== 'moving') actions += '<button class="btn tall quiet" type="button" data-act="pickGame">Choose another folder</button>';
      below = s.firstStart ? shortcutOpt() : cacheLine(s);
    }

    stage.dataset.mode = st === 'running' ? 'running' : prep ? 'preparing' : t ? 'ended' : v.k === 'cant' ? 'cant' : s.firstStart ? 'first' : 'home';
    patch($('#s-verdict'), verdictHTML(v));
    patch($('#s-figure'), figure);
    patch($('#s-actions'), actions);
    patch($('#s-below'), below);
    if (bar) meter(b);
    renderBar(v);
  }

  // the host's words for a folder with no game in it, said shorter
  function setupWords(e) {
    if (/executable is not in that folder/i.test(e)) return 'The game isn’t in that folder or the folders inside it. Choose another.';
    return e;
  }

  function renderBar(v) {
    const pip = $('.tools [data-drawer="pc"] .pip');
    pip.className = 'pip ' + (v.k === 'checking' || v.again ? 'is-wait' : v.cls || '');
    $('.tools [data-drawer="pc"]').setAttribute('aria-label', v.k === 'checking' ? 'PC check: checking' : 'PC check: ' + v.word);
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
    if (u.applying) return '<span class="upd is-busy" role="status">' + icon('spin', 'spin') + 'Updating…</span>';
    if (u.stage === 'ready') {
      const wait = gameOn(s) || (s.busy && (s.busy.stage === 'clearing' || s.busy.stage === 'moving'));
      return '<button class="upd" type="button" data-act="update" data-key="upd"' + (wait ? ' aria-disabled="true" aria-describedby="tip-upd"' : '') + '>' +
        '<span class="dot" aria-hidden="true"></span>Update ready' + V(u.version) +
        (wait ? '<span class="tip" role="tooltip" id="tip-upd">' + (gameOn(s) ? 'After the game has closed' : 'After the current job') + '</span>' : '') + '</button>';
    }
    if (u.stage === 'available') {
      return '<button class="upd" type="button" data-act="updPage" data-key="upd"><span class="dot" aria-hidden="true"></span><span class="t">LARPSLOP ' + V(u.version) + ' is out</span>' + icon('ext') + '</button>';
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
      if ((m = /^\s{0,3}(#{1,6})\s+(.*?)\s*#*\s*$/.exec(line))) { flush(); out.push('<h5 class="nh' + Math.min(3, m[1].length) + '">' + inline(m[2]) + '</h5>'); return; }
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
  const notesBox = (md, label) => '<div class="notes" tabindex="0" role="document" aria-label="' + esc(label) + '">' + notesHTML(md) + '</div>';

  // "What's new": this version's notes, kept from the last look at the releases; without them, its page
  function whatsNew() {
    const u = (S && S.update) || {};
    if (!u.currentNotes) { send('open', { what: 'notes' }); return; }
    dialog({
      title: 'What’s new in LARPSLOP ' + ((S && S.version) || ''), body: notesBox(u.currentNotes, 'Release notes') +
        '<button class="btn sm quiet dlg-link" type="button" data-act="updNotesPage">The release’s page' + icon('ext') + '</button>',
      yes: 'Close', wide: true,
    });
  }

  function updateDialog() {
    const u = (S && S.update) || {};
    if (u.stage !== 'ready' || u.applying || gameOn(S)) return;
    dialog({
      title: 'Update to LARPSLOP ' + u.version + '?',
      lead: 'LARPSLOP closes, puts the new version in its folder and opens again, in a few seconds. Your saves, settings and caches stay as they are.',
      wide: !!u.notes,
      body: (u.notes ? notesBox(u.notes, 'What’s new in ' + u.version) : '') +
        '<p class="dlg-note">A new larp.exe can make the next start compile the pipelines again, about 15 minutes on the tested PC.</p>' +
        '<p class="dlg-note">' + (u.auto ? 'Not now: it goes in by itself the next time LARPSLOP starts.' : 'Not now: Settings, About has it.') + '</p>' +
        '<button class="btn sm quiet dlg-link" type="button" data-act="updPage">What’s new in ' + esc(u.version) + icon('ext') + '</button>',
      yes: 'Restart and update', no: 'Not now', onYes: () => send('updateApply'),
    });
  }

  // ---------------------------------------------------------------- the bar the Play slab becomes

  function soFar(iso) { const t = since(iso); return (t < 60 ? Math.round(t) + ' s' : Math.floor(t / 60) + ' min') + ' so far'; }

  // the bar's own words: what on the left, the time on the right (the counts are in the line above it). Only the time
  // so far, never a time left: the pace at the start is far slower than later on (an estimate from it said 100+ min),
  // so COMPILE_NOTE says that instead.
  function meterWords(b) {
    const c = b.compile;
    if (!c) return { what: 'Starting the game', num: '', frac: 1 };
    // how far, as a share of the pipelines, and the time so far (no time left, as above)
    const pct = c.of ? Math.floor((Math.min(c.made, c.of) / c.of) * 100) + ' %' : '';
    const num = pct ? pct + ' · ' + soFar(c.began) : soFar(c.began);
    return { what: 'Compiling pipelines', num: num, frac: c.of ? Math.min(1, c.made / c.of) : null };
  }

  function meter(b) {
    const m = $('#meter');
    if (!m) return;
    const P = meterWords(b);
    const num = esc(P.num);
    $$('[data-m="what"]', m).forEach((e) => { e.textContent = P.what; });
    $$('[data-m="num"]', m).forEach((e) => { if (e.__html !== num) { e.innerHTML = num; e.__html = num; } });
    const pct = P.frac == null ? 0 : Math.round(P.frac * 1000) / 10;
    $('.ink', m).style.clipPath = 'inset(0 ' + (100 - pct) + '% 0 0)';
    m.classList.toggle('is-busy', P.frac == null);
    m.setAttribute('aria-label', P.what);
    if (P.frac == null) m.removeAttribute('aria-valuenow'); else m.setAttribute('aria-valuenow', String(Math.round(pct)));
    m.setAttribute('aria-valuetext', P.num ? P.what + ', ' + P.num : P.what);
  }

  // clocks that move while the game runs or the bar works
  let ticker = 0;
  function tick() {
    const st = S && S.busy && S.busy.stage;
    const live = st === 'running' || st === 'compiling';
    if (live && !ticker) ticker = setInterval(() => {
      const b = S && S.busy;
      if (!b) return;
      $$('[data-clock="run"]').forEach((e) => { e.textContent = clockText(since(b.since)); });
      if (b.compile) meter(b);
      busyLine(S);
    }, 1000);
    if (!live && ticker) { clearInterval(ticker); ticker = 0; }
  }

  // ================================================================ drawers
  //
  // LarpSlop.drawer(id, spec) registers one. spec:
  //   title       the header's words
  //   width       'pc' (680 px) | 'wide' (680 px) | nothing (560 px)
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

  // `quiet`: opened by itself (the last tab at a start, the host's "tab"), not by the player: the panel takes the focus
  function openDrawer(id, opts, quiet) {
    const spec = DRAWERS[id];
    if (!spec) return;
    const was = openId;
    if (openId && openId !== id) closeDrawer(true);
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
    if (id === 'settings' || id === 'log') send('set', { key: 'lastTab', value: id });
    else if (was === 'settings' || was === 'log') send('set', { key: 'lastTab', value: 'play' });
    setTimeout(() => {
      if (openId !== id) return;
      const f = quiet ? spec.el : $('[data-autofocus]', spec.el) || $('.dh [data-act="close"]', spec.el);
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
    if (was === 'settings' || was === 'log') send('set', { key: 'lastTab', value: 'play' });
    if (opener && document.contains(opener) && !opener.closest('[inert]')) opener.focus({ preventScroll: true });
    opener = null;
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
    const c = b && b.compile;
    if (st === 'running') h = '<span class="live-dot"></span>Playing' + SEP + clockText(since(b.since));
    else if (st === 'compiling') {
      h = icon('spin', 'spin') + 'Compiling pipelines';
      if (c && c.of) h += SEP + Math.floor((100 * c.made) / c.of) + ' %';
    } else if (st === 'starting') h = icon('spin', 'spin') + 'Starting the game';
    else if (st === 'clearing') h = icon('spin', 'spin') + 'Clearing ' + esc(b.what);
    else if (st === 'moving') h = icon('spin', 'spin') + moveText(b);
    if (el.__html !== h) { el.innerHTML = h; el.__html = h; }
    el.hidden = !h;
  }

  // ---------------------------------------------------------------- the PC check drawer
  //
  // "Editorial precision": the verdict (status glyph, the word in its colour, one sentence, the last session), "Your PC"
  // (one row per part in a fixed order: part glyph | part | what this PC has | status word and glyph, a note under it;
  // the parts that are fine share one quiet line), and "How it runs on the tested PC" (what larp measured there). Check
  // again sits in the drawer's header.

  // Status glyphs, one family on a 16 grid. Filled: a known result (fine or tested: a check; falls short: !; blocks: x).
  // A ring: not known on real hardware (not tried yet: empty; couldn't check: a dash). Only the "Should run" verdict
  // puts a check in the ring, and only "Can't run yet" an arrow down (one thing to get, then it runs).
  const INK = '#0e0d14';
  const SG = {
    ok: '<circle cx="8" cy="8" r="7" fill="currentColor"/><path d="M4.9 8.3l2.1 2.1 4.1-4.4" fill="none" stroke="' + INK + '" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"/>',
    meets: '<circle cx="8" cy="8" r="6.3" fill="none" stroke="currentColor" stroke-width="1.4"/><path d="M5.2 8.25l1.85 1.85 3.75-4" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"/>',
    warn: '<circle cx="8" cy="8" r="7" fill="currentColor"/><path d="M8 4.5v4.3" stroke="' + INK + '" stroke-width="1.8" stroke-linecap="round"/><circle cx="8" cy="11.3" r="1.05" fill="' + INK + '"/>',
    bad: '<circle cx="8" cy="8" r="7" fill="currentColor"/><path d="M5.7 5.7l4.6 4.6M10.3 5.7l-4.6 4.6" stroke="' + INK + '" stroke-width="1.7" stroke-linecap="round"/>',
    get: '<circle cx="8" cy="8" r="6.3" fill="none" stroke="currentColor" stroke-width="1.4"/><path d="M8 4.9v6M5.45 8.45L8 11l2.55-2.55" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"/>',
    ring: '<circle cx="8" cy="8" r="6.3" fill="none" stroke="currentColor" stroke-width="1.4"/>',
    unk: '<circle cx="8" cy="8" r="6.3" fill="none" stroke="currentColor" stroke-width="1.4" stroke-dasharray="2.6 2.35"/><path d="M5.6 8h4.8" stroke="currentColor" stroke-width="1.6" stroke-linecap="round"/>',
    busy: '<circle cx="8" cy="8" r="6.3" fill="none" stroke="currentColor" stroke-opacity=".3" stroke-width="1.4"/><path d="M8 1.7a6.3 6.3 0 0 1 6.3 6.3" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round"/>',
  };
  const sg = (g, cls) => '<svg class="sg ' + (cls || '') + '" viewBox="0 0 16 16" aria-hidden="true">' + SG[g] + '</svg>';
  // a row's status: [glyph, colour, the word for screen readers when the row shows none]
  const PST = { tested: ['ok', 'is-ok', 'tested'], ok: ['ok', 'is-ok', 'fine'], new: ['ring', 'is-warn', 'not tried yet'],
                warn: ['warn', 'is-warn', 'falls short'], bad: ['bad', 'is-bad', 'blocks the game'], unk: ['unk', 'is-unk', 'couldn’t check'] };

  // what a fix asks, for the "Can't run yet" sentence
  const FIX = { 'vcrt-missing': 'get the Visual C++ runtime', 'disk-full': 'free some space', 'game-missing': 'choose the game folder',
                'game-dlls': 'copy the whole game folder over once more', 'larp-missing': 'unpack the whole zip again',
                'files-missing': 'unpack the whole zip again' };

  // can't run, in the drawer: only what fails, the card first
  function cantSay(fails) {
    const has = (id) => fails.filter((r) => r.id === id)[0];
    const g = has('gpu'), c = has('cpu'), m = has('ram'), o = has('os');
    const out = [];
    if (g && g.reason !== 'no-card') out.push('The graphics card is too old for the game.');
    if (g && g.reason === 'no-card') out.push('No graphics card the game can use was found.');
    if (c) out.push(cpuSay(c));
    if (m) out.push('This PC has too little memory for the game.');
    if (o) out.push(o.reason === 'os-32bit' ? 'The game needs 64-bit Windows.' : 'This Windows is too old for the game.');
    return out.slice(0, 2).join(' ');
  }
  function fixSay(fails) {
    if (fails.length === 1 && fails[0].reason === 'game-version') return 'This copy is a different version from the one LARPSLOP runs.';
    const w = fails.map((r) => FIX[r.reason]);
    if (!w.length || !w.every(Boolean)) return 'Fix the ' + (fails.length === 1 ? 'thing' : fails.length + ' things') + ' below, then check again.';
    const t = joinAnd(w);
    return t.charAt(0).toUpperCase() + t.slice(1) + ' below, then check again.';
  }

  // The drawer's verdict: {g (glyph), cls, word, say}, from the home's judge and the rows the drawer shows.
  function pcVerdict(s, v, yours) {
    if (v.k === 'tested') return { g: 'ok', cls: 'is-ok', word: 'Tested', say: 'Same graphics card and processor as the PC it was tested on.' };
    if (v.k === 'none') return { g: 'unk', cls: 'is-unk', word: v.title || 'Couldn’t check this PC', say: 'You can still try Play.' };
    if (v.k === 'cant') {
      const fails = v.fails || [];
      if (v.fixable) return { g: 'get', cls: 'is-warn', word: 'Can’t run yet', say: fixSay(fails) };
      return { g: 'bad', cls: 'is-bad', word: 'Can’t run', say: cantSay(fails.filter((r) => HARD.indexOf(r.id) >= 0)) };
    }
    // should: what is untried, and how many rows below fall short (never "has everything" while one does)
    const R = rowsOf(s.compat);
    const tried = yours.rows.filter((x) => TRY_WORD[x.id] && notTried(R[x.id])).map((x) => TRY_WORD[x.id]);
    const warns = yours.rows.filter((x) => x.st === 'warn');
    const unk = yours.rows.filter((x) => x.st === 'unk');
    const slow = warns.every((x) => R[x.id] && SLOW[R[x.id].reason]);
    const count = warns.length ? (warns.length === 1 ? '1 thing' : warns.length + ' things') + ' below ' + (slow ? 'may slow it down.' : 'may get in its way.') : '';
    let say;
    if (tried.length) say = 'Nothing blocks the game, but this ' + joinAnd(tried) + (tried.length > 1 ? ' haven’t' : ' hasn’t') + ' been tried yet.' + (count ? ' ' + count : '');
    else if (count) say = 'Nothing blocks the game, but ' + count;
    else if (unk.length) say = 'Nothing blocks the game, but the ' + joinAnd(unk.map((x) => PART[x.id] || x.k.toLowerCase())) + ' couldn’t be checked.';
    else say = 'It has everything the game needs.';
    return { g: 'meets', cls: 'is-warn', word: 'Should run', say: say };
  }

  // one row: part glyph | part | what this PC has | status word and glyph; the note under it. A row's one action sits on
  // its first line, left of the status, so every glyph keeps one right edge. A sub-row (card memory under its card) has
  // no glyph, and its divider starts at the label column.
  function rowHTML(p, o) {
    const m = PST[p.st];
    const word = p.tag ? '<span class="w">' + esc(p.tag) + '</span>' : '<span class="sr">' + m[2] + '</span>';
    const st = '<span class="st ' + m[1] + '">' + word + sg(m[0]) + '</span>';
    const a = p.act;
    const end = a ? '<span class="end">' + st + '<button class="btn sm' + (o.primary === p ? ' primary' : '') + '" type="button" data-act="' + a[0] +
      '" data-key="pc-' + a[0] + '"' + (a[2] ? ' aria-label="' + esc(a[2]) + '"' : '') + '>' + esc(a[1]) + (a[3] ? icon(a[3]) : '') + '</button></span>' : st;
    const note = p.lines.length ? '<div class="nt"><p>' + p.lines.join('<br>') + '</p></div>' : '';
    return '<li class="prow' + (p.sub ? ' sub' : '') + '" data-st="' + p.st + '">' + (p.sub ? '<span></span>' : icon(p.ic, 'pi')) +
      '<span class="k">' + esc(p.k) + '</span><span class="v">' + esc(p.v) + (p.x ? '<span class="x">' + esc(p.x) + '</span>' : '') + '</span>' +
      end + note + '</li>';
  }
  // the parts that are fine: one quiet line in the text column, one status for all of them
  const fineHTML = (list) => '<li class="prow fine" data-st="ok"><span class="fl">' + list.map((t) => '<span class="fi">' + esc(t) + '</span>').join(SEP) +
    '</span><span class="st is-ok"><span class="sr">' + (list.length > 1 ? 'all fine' : 'fine') + '</span>' + sg('ok') + '</span></li>';

  function pcBody(s) {
    const c = s.compat, v = judge(c);
    if (v.k === 'checking' || (c && c.state === 'checking')) return checkingHTML(s);
    const cant = v.k === 'cant' && !v.fixable;
    const yours = pcRows(s, cant);
    const V = pcVerdict(s, v, yours);
    // when a fix is all that stands between the player and the game, its button is the drawer's one primary action
    // (the runtime's when it is missing, else the first fix's)
    let primary = null;
    if (v.k === 'cant' && v.fixable) {
      const fixes = yours.rows.filter((x) => x.st === 'bad' && x.act);
      primary = fixes.filter((x) => x.id === 'vcrt')[0] || fixes[0] || null;
    }
    // the last session, as long as the home says it was, with its own frame rate (only when it has its figures, which a
    // session under 30 s of play lacks: an older session's are not shown instead)
    const x = lastGame(s), st = x && x.stats;
    const last = st ? '<p class="last"><span class="lk">Last session</span><span><b>' + mins(x.seconds != null ? x.seconds : st.playSeconds) + '</b>' + SEP +
      '<b>' + fps(st.fpsAvg) + ' fps</b> average</span></p>' : '';
    let h = '<section class="pcv ' + V.cls + '" aria-labelledby="pcv-w">' + sg(V.g, 'big') + '<h3 id="pcv-w">' + esc(V.word) + '</h3>' +
      '<p class="say">' + esc(V.say) + '</p>' + last + '</section>';
    if (yours.rows.length || yours.fine.length) {
      h += '<section class="pcs" aria-labelledby="yours-t"><div class="pcs-h"><h4 id="yours-t">Your PC</h4></div><ul class="plist surface">' +
        yours.rows.map((p) => rowHTML(p, { primary: primary })).join('') + (yours.fine.length ? fineHTML(yours.fine) : '') + '</ul></section>';
    }
    // the hardware can't run it: nothing to promise, so no numbers from the tested PC (one fix away, they still hold)
    if (!cant && v.k !== 'none') h += runsHTML(s, v);
    return h;
  }

  // The first check, or Check again: the verdict's place says so; the parts keep the result's order. A first check has
  // read nothing yet; Check again shows what the last one read while it reads again.
  function checkingHTML(s) {
    const R = rowsOf(s.compat), g = R.gpu, vr = R.vram;
    const vramRow = !!(vr && vr.status === 'warn' && !(g && g.status === 'fail'));
    const rows = PARTS.filter((P) => MAIN[P[0]] && (P[0] !== 'vram' || vramRow)).map((P) => {
      const id = P[0], r = R[id], val = r ? valueOf(id, r, s) : '';
      const x = id === 'gpu' && !vramRow && vr && vr.gb != null ? '<span class="x">' + vr.gb + ' GB</span>' : '';
      return '<li class="prow' + (id === 'vram' ? ' sub' : '') + '" data-st="busy">' + (id === 'vram' ? '<span></span>' : icon(P[1], 'pi')) +
        '<span class="k">' + P[2] + '</span><span class="v' + (val ? '' : ' wait') + '">' + (val ? esc(val) + x : 'Checking') + '</span>' +
        '<span class="st is-unk"><span class="sr">checking</span>' + sg('busy', 'turn') + '</span></li>';
    }).join('');
    return '<section class="pcv is-busy" aria-labelledby="pcv-w" aria-busy="true">' + sg('busy', 'big turn') + '<h3 id="pcv-w">Checking your PC</h3>' +
      '<p class="say">This takes a few seconds.</p></section>' +
      '<section class="pcs" aria-labelledby="yours-t"><div class="pcs-h"><h4 id="yours-t">Your PC</h4></div><ul class="plist surface">' + rows + '</ul></section>';
  }

  // only what larp measured on the tested PC (state.compat.reference wins); the player's own last session sits under
  // the verdict instead
  function runsHTML(s, v) {
    const ref = Object.assign({}, REF, (s.compat && s.compat.reference) || {});
    const kept = !!(s.caches && s.caches.kept);
    const figs = [['Driving', '<b>' + n(ref.driveFps) + ' fps</b> average'], ['Camera spin', '<b>' + n(ref.spinFps) + ' fps</b> at a ' + n(ref.spinCap) + ' fps cap']];
    // once the pipelines are kept on this PC, its first start is behind the player
    if (!kept) figs.push(['First start', 'about <b>' + n(ref.firstStartMin) + ' min</b>, once', 'The first start compiles the game’s pipelines, only once']);
    // not tested: the numbers come from other hardware, and the heading says so where the eye lands
    const aside = v.k === 'tested' ? '' : '<span class="aside">Measured on ' + esc(noMaker(ref.card).replace(/^Radeon\s+/, '') + ' + ' + noMaker(ref.cpu)) + '. Yours may differ.</span>';
    return '<section class="pcs" aria-labelledby="runs-t"><div class="pcs-h"><h4 id="runs-t">How it runs on the tested PC</h4>' + aside + '</div>' +
      '<div class="surface runs"><dl class="figs">' + figs.map((f) => '<div' + (f[2] ? ' title="' + f[2] + '"' : '') + '><dt>' + f[0] + '</dt><dd>' + f[1] + '</dd></div>').join('') + '</dl>' +
      '<p class="cap">A ' + n(ref.driveMin) + '-minute drive at the 30 fps cap averaged ' + n(ref.driveFps) + ' fps at up to ' + n(ref.driveDrawsMax) +
      ' draws a frame, with a few frames over 50 ms. A camera spin at a ' + n(ref.spinCap) + ' fps cap took ' + n(ref.spinMs) + ' ms a frame on average.</p>' +
      '</div></section>';
  }

  // a drawer body whose content runs past the window's bottom fades out there until it is scrolled to the end, so a
  // cut-off row reads as "more below" (only the bottom padding hidden is not "more")
  function pcFade() {
    const d = $('#d-pc .db');
    if (!d) return;
    const pad = parseFloat(getComputedStyle(d).paddingBottom) || 0;
    d.toggleAttribute('data-more', d.scrollHeight - d.clientHeight - d.scrollTop > Math.max(2, pad - 4));
  }
  document.addEventListener('scroll', (e) => { if (e.target && e.target.classList && e.target.classList.contains('db') && e.target.closest('#d-pc')) pcFade(); }, true);

  // Check again, in the header; while a check runs it waits
  function pcTools(s) {
    const busy = !s.compat || s.compat.state === 'checking';
    return '<button class="btn sm recheck" type="button" data-act="recheck" data-key="recheck"' + (busy ? ' aria-disabled="true"' : '') + '>' +
      icon('refresh') + '<span class="l">Check again</span></button>';
  }

  drawer('pc', {
    title: 'PC check',
    width: 'pc',
    tools: true,
    render: function (body, s) {
      if (!body.__built) { body.innerHTML = '<div class="db pcb"></div>'; body.__built = true; }
      patch($('.dh-tools', DRAWERS.pc.el), pcTools(s));
      patch($('.db', body), pcBody(s));
      pcFade();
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
    return diff === 0 ? 'Today' : diff === 1 ? 'Yesterday' : d.toLocaleDateString('en-GB', { day: 'numeric', month: 'short' });
  }
  const whenText = (iso) => dayText(iso) + ', ' + hhmm(iso);
  // a time today as 21:04, an older one with its day
  const atText = (iso) => (dayText(iso) === 'Today' ? hhmm(iso) : whenText(iso));
  const bytesText = (b) => (b == null ? '' : b >= 1e12 ? (b / 1e12).toFixed(1) + ' TB' : Math.round(b / 1e9) + ' GB');

  // ---------------------------------------------------------------- Settings

  const CATS = [['game', 'Game', 'disc'], ['display', 'Display', 'monitor'], ['controls', 'Controls', 'pad'],
                ['caches', 'Caches', 'stack'], ['advanced', 'Advanced', 'code'], ['about', 'About', 'info']];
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
      dialog({ title: 'Change not saved', lead: m.error, yes: 'OK' });
    }
    const line = $('#d-settings .saved');
    if (!line) return;
    if (m.error) { line.classList.remove('is-on'); return; }
    const running = !!(S && S.busy && /^(starting|compiling|running)$/.test(S.busy.stage || ''));
    line.innerHTML = icon('check') + esc(m.message || (running ? 'Saved for the next launch' : 'Saved'));
    line.classList.add('is-on');
    clearTimeout(savedTimer);
    savedTimer = setTimeout(() => line.classList.remove('is-on'), 4000);
  }

  // a row: its name and a short note on the left, the value and the control on the right
  function srow(name, note, value, cls) {
    return '<div class="srow' + (cls ? ' ' + cls : '') + '"><div class="sk"><span class="nm">' + name + '</span>' + (note || '') + '</div>' +
      (value ? '<div class="sv">' + value + '</div>' : '') + '</div>';
  }
  const small = (t) => (t ? '<small>' + t + '</small>' : '');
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
    return st === 'running' || st === 'starting' || st === 'compiling' ? 'Wait until the game has closed.' : 'Wait until the current job has finished.';
  }
  // the cache folder's Change, Use the default and Move: not while the game runs, a job is on, the update goes in, or
  // a new folder is being checked (the host refuses them then too: CacheChangeBlocked)
  function cacheWhy(s) {
    const st = s.busy && s.busy.stage, c = s.caches || {};
    if (st === 'moving') return 'Wait until the caches have moved.';
    if (st === 'running' || st === 'starting' || st === 'compiling') return 'Close the game before changing the cache folder.';
    if (st) return 'Wait until the current job has finished.';
    if (c.planning) return 'Wait until the new folder has been checked.';
    if (s.update && s.update.applying) return 'Wait until LARPSLOP has updated.';
    return '';
  }
  function moveBtn(s) {
    const c = s.caches || {}, on = !!c.planning || (s.busy && s.busy.stage === 'moving');
    const why = cacheWhy(s) || (s.save && (s.save.importing || s.save.backingUp) ? 'Wait until the saves are imported or backed up.' : '');
    return sbtn(c.planning ? 'Checking…' : on ? 'Moving…' : 'Move…', 'moveCaches', { ic: on ? 'spin' : 'folder', spin: on, why: on ? 'Working on it.' : why, key: 'move-caches' });
  }

  // Settings, Advanced: the card's generation (Switches.AmdGen) and what larp turns on by itself for it (catalog.rs defaults)
  const CARD_GEN = { rdna1: 'AMD Radeon RX 5000', rdna2: 'AMD Radeon RX 6000', rdna3: 'AMD Radeon RX 7000', rdna4: 'AMD Radeon RX 9000' };
  const CARD_FIXES = {
    rdna2: ['Heap reads in pixel programs taken once per wave (the RX 6000 driver’s wrong addresses)', 'Two compute programs marked non-uniform for the same fault'],
    rdna3: ['Pipeline 06a8af4c912176a2 left out: AMD’s driver hangs on it in a zoom-in in story missions'],
    rdna4: ['Pipeline 06a8af4c912176a2 left out: AMD’s driver hangs on it in a zoom-in in story missions',
      'Buffer sizes measured through a handle of their own (the RX 9000 compiler’s fault)'],
  };
  const RESET = {
    game: 'Turn minimization back on and automatic backups off. Your folders, existing backups, saves and shortcut stay as they are.',
    display: 'Restore the console, resolution, frame cap and picture settings, including brightness. Extra switches stay in place.',
    controls: 'Restore input preferences and all key bindings for both layouts.',
    caches: 'Restore the size limit and compilation choices. Your cache files and folder stay in place.',
    advanced: 'Remove all extra switches and restore the original troubleshooting and sound settings.',
  };
  const profile = (action, name) => send('profile', { action, name });
  function resetCategory() {
    const id = cat, name = CATS.find((x) => x[0] === id)[1];
    dialog({ title: 'Reset ' + name + ' settings?', lead: RESET[id], no: 'Cancel', yes: 'Reset', danger: true, onYes: () => profile('reset', id) });
  }
  function recommendation(s) {
    const r = rowsOf(s.compat), gb = r.vram && r.vram.gb;
    if (!gb || (r.gpu && r.gpu.status === 'fail')) return '';
    const choice = gb <= 8 ? 'Performance' : gb < 16 ? 'Balanced' : 'Quality';
    return 'Try ' + choice + ' first on your ' + gb + ' GB card.';
  }
  const PRESETS = {
    Performance: '936p, Performance upscaling, textures two levels down',
    Balanced: '1080p, Balanced upscaling, textures one level down',
    Quality: '1440p, Quality upscaling, full textures',
  };
  function choosePreset() {
    const now = (S.profiles || {}).preset || 'Custom';
    const rows = Object.keys(PRESETS).map((name) => '<label class="preset-option"><input type="radio" name="preset" value="' + name + '"' +
      (now === name ? ' checked' : '') + '><span>' + name + small(PRESETS[name]) + '</span></label>').join('');
    let name = now;
    dialog({ title: 'Graphics preset', lead: recommendation(S), no: 'Cancel', yes: 'Apply preset',
      body: rows + '<p class="dlg-note">All three use automatic upscaling, a 30 fps cap and 16:9 output. Frame generation and moving shadows are off. Adjust any of these choices to make a custom setup.</p>' +
        ((S.settings.extra || '').trim() ? '<p class="dlg-warn">Extra switches still take priority over the preset.</p>' : ''),
      onOpen: (body) => {
        $('#dlg-yes').disabled = name === 'Custom';
        body.onchange = (e) => { name = e.target.value; $('#dlg-yes').disabled = !PRESETS[name]; };
      },
      onYes: () => profile('preset', name),
    });
  }
  function manageProfiles() {
    const p = S.profiles || {}, names = p.names || [];
    const item = (label, action, i) => sbtn(label, action, { data: ' data-i="' + i + '"', key: action + i, cls: action === 'loadProfile' ? '' : 'quiet' });
    dialog({ title: 'Settings profiles', wide: true, no: 'Close', yes: 'Save new profile',
      lead: 'Keep a named copy of your display, compilation and advanced settings, including extra switches. Saves, folders and key bindings stay separate.',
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
  function useProfile(el, action) {
    const name = (S.profiles.names || [])[Number(el.dataset.i)] || '';
    const title = { load: 'Load “' + name + '”?', replace: 'Replace “' + name + '”?', delete: 'Delete “' + name + '”?', restore: 'Restore last working settings?' };
    const lead = action === 'delete' ? 'The current settings stay as they are.' : action === 'replace' ? 'Overwrite the saved profile with your current settings.' :
      'Replace your current display, compilation and advanced settings, including extra switches.';
    dialog({ title: title[action], lead, yes: { load: 'Load', restore: 'Restore', delete: 'Delete', replace: 'Replace' }[action],
      danger: action === 'delete' || action === 'replace', no: 'Cancel', onNo: manageProfiles, onYes: () => profile(action, name) });
  }

  const PANES = {
    game: function (s) {
      const g = s.game || {}, p = s.paths || {}, sc = s.shortcut || {}, save = s.save || {};
      // (a folder without the game, or a step that failed: the host's words, under the folder)
      const err = s.setupError ? '<p class="snote">' + icon('bang') + '<span>' + esc(setupWords(s.setupError)) + '</span></p>' : '';
      let h = srow('Game folder', (g.set ? pathHTML(g.dir || '') + small(g.version ? 'Your copy, version ' + esc(g.version) : '') : small('Not chosen yet.')) + err,
        sbtn(g.set ? 'Change' : 'Choose', 'pickGame'));
      const cerr = (s.caches || {}).error ? '<p class="snote">' + icon('bang') + '<span>' + esc(s.caches.error) + '</span></p>' : '';
      // (Change folder and Use the default only point the game at another folder; Move takes the caches along)
      const cwhy = cacheWhy(s);
      h += srow('Cache folder', pathHTML(p.cache || '') + small((p.cacheFree != null ? bytesText(p.cacheFree) + ' free. ' : '') +
          'Change folder starts fresh at the new location. Move copies and verifies your caches before removing the originals.') + cerr,
        (p.cacheCustom ? sbtn('Use the default', 'defaultCache', { cls: 'quiet', why: cwhy }) : '') + sbtn('Change folder', 'pickCache', { why: cwhy }) + moveBtn(s), 'col');
      h += srow('Desktop shortcut', '', togHTML(!!sc.exists, 'Desktop shortcut', 'data-act="shortcut"', 'shortcut'));
      const set = s.settings || {};
      h += srow('Minimize when the game starts', small('Once the game takes its input, this window goes to the taskbar. Closed while the game runs, it waits in the notification area.'),
        togHTML(set.minimizeOnPlay !== false, 'Minimize when the game starts', 'data-act="tog" data-set="minimizeOnPlay"', 'minimizeOnPlay'));
      // the saves: their folder, Open, Import (another build's saves, a copy of them, or a .zip of them). While the saves
      // folder is empty the first Play copies in the earlier launcher's saves, else the save shipped beside the launcher.
      const placed = save.here ? '' : save.earlier ? ' The first start copies in the ones the earlier launcher kept and leaves its folder as it is.'
                   : save.bundled ? ' The first start places the save that comes with LARPSLOP.' : '';
      const iwhy = busyWhy(s) || (save.importing ? 'Wait until the saves are imported.' : '') || (save.backingUp ? 'Wait until the backup is saved.' : '');
      // how many, and the newest's time (counted by the host at the start, after a game and after an import)
      const have = save.count > 0 ? plural(save.count, 'save', 'saves') + (save.latest ? ', the newest from ' + atText(save.latest) : '') + '. '
                 : save.count === 0 ? 'No saves yet. ' : '';
      const st = s.busy && s.busy.stage, gameOn = st === 'running' || st === 'starting' || st === 'compiling';
      const bwhy = gameOn ? 'Close the game first: it writes the saves while it runs.' : save.importing ? 'Wait until the saves are imported.' : save.backingUp ? 'The backup is being saved.' : '';
      h += srow('Saves', pathHTML(save.dir || '') + small(have + 'Kept apart from other builds’ saves. Import copies theirs in.' + placed),
        (save.count > 0 || save.backups > 0 ? sbtn('Manage', 'savesManage', { cls: 'quiet', key: 'saves-manage', why: iwhy }) : '') +
        (save.count > 0 ? sbtn('Back up', 'backupSaves', { ic: save.backingUp ? 'spin' : 'pkg', spin: save.backingUp, why: bwhy, key: 'saves-backup' }) : '') +
        sbtn('Import', 'importSave', { ic: 'down', why: iwhy }) + sbtn('Open', 'open', { ic: 'out', data: ' data-what="saves"', key: 'open-saves', cls: 'quiet' }), 'col');
      const keep = save.autoBackups || 0;
      h += srow('Automatic backups', small('Keep a copy before starting the game' + (s.privateTest ? '' : ' or installing an update') +
        '. Restore it from Manage. Manual backups are kept separately.'),
        '<div class="seg sm" role="radiogroup" aria-label="Automatic backups" data-set="autoBackups">' +
        [0, 3, 5, 10].map((k) => '<button type="button" role="radio" data-value="' + k + '" data-key="backups-' + k +
          '" aria-checked="' + (k === keep) + '" tabindex="' + (k === keep ? 0 : -1) + '">' + (k ? 'Keep ' + k : 'Off') + '</button>').join('') + '</div>', 'col');
      return h;
    },
    display: function (s) {
      const set = s.settings || {};
      const why = busyWhy(s);
      let h = srow('Graphics preset', small(recommendation(s)), sbtn((s.profiles || {}).preset || 'Custom', 'choosePreset', { why })) +
        srow('Settings profiles', small('Save a setup or restore the last working settings.'), sbtn('Manage', 'profiles', { why })) +
        '<h4 class="sgrp">Console and output</h4>' + srow('Performance panel', small('Shown from the start: frame rate, frame times and memory, top left. F9 shows and hides it in the game.'),
        togHTML(!!set.perfPanel, 'Performance panel', 'data-act="tog" data-set="perfPanel"', 'perfPanel'));
      // one choice of a segmented setting: `key` the setting, `now` its value; `why`: it cannot be picked, and why
      const radio = (key, now, v, label, full, why) => {
        const on = now === v;
        return '<button type="button" role="radio" data-value="' + v + '" data-key="' + key + '-' + (v || 'own') + '" aria-checked="' + on + '" tabindex="' + (on ? 0 : -1) + '"' +
          (why ? ' aria-disabled="true" title="' + esc(why) + '"' : full ? ' title="' + full + '"' : '') + '>' + label + '</button>';
      };
      // (the console the game runs as: the Series X unless the Series S is picked and FSR or DLSS is here to draw it)
      const con = set.console === 'series-s' ? 'series-s' : 'series-x';
      const sBlocked = set.seriesSBlocked ? 'Series S needs FSR, DLSS or XeSS. ' + set.seriesSBlocked + '.' : '';
      h += '<div class="srow"><div class="sk"><span class="nm" id="l-con">Console</span>' +
        small('The Xbox the game runs as. As a Series S it takes its lighter settings: 1920 × 1080, less detail and less memory, for laptops and smaller cards.' +
          (sBlocked ? ' ' + esc(sBlocked) : '')) + '</div>' +
        '<div class="sv"><div class="seg sm" role="radiogroup" aria-labelledby="l-con" data-set="console">' + radio('console', con, 'series-x', 'Series X') +
        radio('console', con, 'series-s', 'Series S', '', sBlocked) + '</div></div></div>';
      // (the sizes larp takes; none picked: the game's own, or the one set in its F10 menu. The ultrawide sizes only with
      // Native ultrawide on, as a Series X: LARP_NATIVE_ULTRAWIDE=1, Game.cs Switches.NativeUltrawide)
      const uwSizes = ['3440x1440', '5120x1440', '3840x1200'];
      const uwWhy = con === 'series-s' ? 'Native ultrawide is for the Series X.' : '';
      const uw = set.hasUltrawide !== false && !!set.nativeUltrawide && !uwWhy;
      const size = uwSizes.indexOf(set.resolution || '') >= 0 && !uw ? '' : set.resolution || '';
      h += '<div class="srow col"><div class="sk"><span class="nm" id="l-res">Resolution</span>' +
        small('The size the game draws at. The game’s own is ' + (con === 'series-s' ? '1920 × 1080 as a Series S' : '3840 × 2160') +
          ', or what you set in its F10 menu; a size picked here overrides it.' + (uw ? ' The wide sizes are for Native ultrawide below.' : '')) + '</div>' +
        '<div><div class="seg sm" role="radiogroup" aria-labelledby="l-res" data-set="resolution">' + radio('resolution', size, '', 'The game’s own') +
        radio('resolution', size, '2560x1440', '1440p', '2560 × 1440') + radio('resolution', size, '1920x1080', '1080p', '1920 × 1080') +
        radio('resolution', size, '1664x936', '936p', '1664 × 936') + radio('resolution', size, '1280x720', '720p', '1280 × 720') +
        (uw ? radio('resolution', size, '3440x1440', '3440 × 1440', '21:9') + radio('resolution', size, '5120x1440', '5120 × 1440', '32:9') +
          radio('resolution', size, '3840x1200', '3840 × 1200', '32:10') : '') + '</div></div></div>';
      // (LARP_NATIVE_ULTRAWIDE=1, off unless turned on: the game draws at an ultrawide size picked above; larp fills the
      // screen with it only once DLSS, FSR or XeSS shows it is native, else it keeps 16:9 between bars)
      if (set.hasUltrawide !== false) h += srow('Native ultrawide', small('For 21:9, 32:9 and 32:10 screens: the game draws at the screen’s own shape instead of 16:9 between bars. ' +
        'Pick the size under Resolution. Its menus and HUD stay 16:9 in the middle. Needs FSR, DLSS or XeSS as the upscaler, which shows the picture is ' +
        'really native; until it does, or if it isn’t, the picture stays 16:9 between bars. Experimental, Series X only.' + (uwWhy ? ' ' + esc(uwWhy) : '')),
        togHTML(uw, 'Native ultrawide', 'data-act="tog" data-set="nativeUltrawide"' + (uwWhy ? ' title="' + esc(uwWhy) + '"' : ''), 'nativeUltrawide', !!uwWhy));
      // (the caps the game itself offers; 30 unless another is picked. A LARP_FRAME_RATE line in the Extra switches wins)
      const rate = set.frameRate || '30', over = set.frameRateExtra || '';
      const overNote = over ? '<p class="snote">' + icon('bang') + '<span>The Extra switches (Advanced) set LARP_FRAME_RATE=' + esc(over) + ': the game uses that instead.</span></p>' : '';
      h += '<div class="srow col"><div class="sk"><span class="nm" id="l-fps">Frame-rate cap</span>' +
        small('The most frames a second the game draws. LARPSLOP is tested at 30 fps; 40 and 60 need a faster PC, and when it can’t keep up, frames come less evenly.') + overNote + '</div>' +
        '<div><div class="seg sm" role="radiogroup" aria-labelledby="l-fps" data-set="frameRate">' + radio('frameRate', rate, '30', '30 fps') + radio('frameRate', rate, '40', '40 fps') +
        radio('frameRate', rate, '60', '60 fps') + '</div></div></div>';
      // ---- upscaling and frame generation: larp's picture settings in the game's settings file (the F10 menu's too),
      // written only while the game is closed, as Controls; an Extra switch for one wins over it for the run
      const c = ctl(s), shWhy = c.running ? 'The game is running: change this in its F10 menu.' : '';
      const pic = c.picture || {}, up = set.upscalers || {}, px = set.pictureExtra || {};
      const pv = (k) => pic[k] || 'default';
      // a picture setting's choices: [value, label, title, why]; `why` (or the game running) makes one unpickable,
      // unless it is the one set
      const pseg = (k, label, choices, note) => {
        const now = pv(k);
        return '<div class="srow col"><div class="sk"><span class="nm" id="l-' + k + '">' + label + '</span>' + note +
          (px[k] ? '<p class="snote">' + icon('bang') + '<span>The Extra switches (Advanced) set ' + esc(px[k]) + ': the game uses that instead.</span></p>' : '') + '</div>' +
          '<div><div class="seg sm" role="radiogroup" aria-labelledby="l-' + k + '" data-seg="pic-' + k + '">' +
          choices.map((x) => radio('pic-' + k, now, x[0], x[1], x[2] || '', now === x[0] ? '' : shWhy || x[3] || '')).join('') + '</div></div></div>';
      };
      const noDlss = 'DLSS needs an NVIDIA RTX card and its model (nvngx_dlss.dll) beside larp.exe.';
      const noFsr = 'The fsr folder that comes with LARPSLOP isn’t beside larp.exe. Download LARPSLOP again.';
      const noXess = 'The xess folder that comes with LARPSLOP isn’t beside larp.exe. Download LARPSLOP again.';
      const isS = con === 'series-s';
      h += '<h4 class="sgrp">Upscaling and frame generation</h4>';
      h += pseg('upscaler', 'Upscaler', [
        ['default', 'Automatic', 'DLSS where the card has it, else FSR'],
        ['fsr', 'FSR', 'AMD FidelityFX Super Resolution', up.fsr === false ? noFsr : ''],
        ['dlss', 'DLSS', 'NVIDIA DLSS', up.dlss ? '' : noDlss],
        ['xess', 'XeSS', 'Intel XeSS: runs on any card', up.xess === false ? noXess : ''],
        ['off', 'Off', 'The game’s own upscaler', isS ? 'Series S needs FSR, DLSS or XeSS for a visible picture.' : ''],
      ], small('Draws the game smaller and sharpens it back up to the full size: smoother frames for little loss of detail. Off: the game’s own upscaler, softer.'));
      // (LARP_FSR_VERSION: which of the FSR upscalers AMD's runtime offers; Automatic, no switch, takes its newest: FSR 4
      // where the card's driver has it. Only while FSR upscales.)
      const upPick = effectiveUpscaler(s), fsrUp = upPick === 'fsr' || (upPick === 'default' && !up.dlss);
      const fvNow = set.fsrVersion || 'auto', fvOver = set.fsrVersionExtra || '';
      const fvWhy = shWhy || (!fsrUp ? 'Choose FSR under Upscaler first.' : up.fsr === false ? noFsr : '');
      const previous = lastGame(s);
      const seen = s.busy && s.busy.fsr ? 'This session used ' + s.busy.fsr : previous && previous.fsr ? 'Last session · ' + previous.fsr : '';
      const fvr = (v, label, title) => radio('fsrVersion', fvNow, v, label, title, fvNow === v ? '' : fvWhy);
      h += '<div class="srow col' + (fsrUp ? '' : ' is-off') + '"><div class="sk"><span class="nm" id="l-fsrv">FSR version</span>' +
        small(fvWhy || 'Automatic lets AMD choose. FSR 4 requests a 4.x upscaler' + (set.cardGen === 'rdna3' ? ' on your RDNA 3 card' : '') +
          '. If your driver doesn’t offer one, AMD chooses an available version. Frame generation is separate.') +
        small(esc(seen)) +
        (fvOver ? '<p class="snote">' + icon('bang') + '<span>The Extra switches (Advanced) set LARP_FSR_VERSION=' + esc(fvOver) + ': the game uses that instead.</span></p>' : '') +
        '</div><div><div class="seg sm" role="radiogroup" aria-labelledby="l-fsrv" data-set="fsrVersion">' + fvr('auto', 'Automatic', 'The newest FSR your driver has') +
        fvr('4', 'FSR 4', 'Request the first FSR 4.x version available for this card') + fvr('3.1', 'FSR 3.1', 'Request FSR 3.1') + '</div></div></div>';
      const upOff = upPick === 'off', offWhy = upOff ? 'The upscaler is off.' : '';
      h += pseg('upscaler_mode', 'Upscaler quality', [
        ['quality', 'Quality', 'Draws at two thirds of the size', offWhy], ['balanced', 'Balanced', 'Draws at 58 % of the size', offWhy],
        ['performance', 'Performance', 'Draws at half the size', offWhy], ['ultra performance', 'Ultra performance', 'Draws at a third of the size', offWhy],
      ].map((x) => (pv('upscaler_mode') === 'default' && x[0] === 'quality' ? ['default'].concat(x.slice(1)) : x)),
        small('How small the game draws before the upscaler: Quality is the sharpest, Performance and below the fastest.'));
      // (sharpening: off or 0.1 to 1; the slider's 0 is off)
      const sharp = pv('upscaler_sharpening'), sharpN = sharp === 'default' || sharp === 'off' ? 0 : Number(sharp);
      h += srow('<span id="l-sharp">Sharpening</span>', small(upOff ? 'The upscaler is off.' : 'Sharpens the upscaled picture. Off at first.') +
        (px.upscaler_sharpening ? '<p class="snote">' + icon('bang') + '<span>The Extra switches (Advanced) set ' + esc(px.upscaler_sharpening) + ': the game uses that instead.</span></p>' : ''),
        '<span class="range"><input type="range" min="0" max="1" step="0.1" value="' + sharpN + '" data-in="sharp" data-key="sharp" data-dec="1" data-zero="Off" aria-labelledby="l-sharp"' +
        (shWhy || upOff ? ' disabled title="' + esc(shWhy || 'The upscaler is off.') + '"' : '') + '><output data-out="sharp" aria-hidden="true"></output></span>', upOff ? 'is-off' : '');
      // (frame generation, crates\larp-gpu\src\dlssfg.rs: FSR's makes one picture between frames (2x), DLSS's as many as the
      // card's NGX offers, up to three (4x). XeSS's (crates\larp-gpu\src\xefg.rs) is Intel's own swap chain, made when the
      // game starts, and makes as many as Intel's runtime offers on the card; it needs libxess_fg.dll and libxell.dll in
      // xess\ (up.xessFg). The generator is the one picked; Automatic: DLSS where its frame generation is here (an RTX card
      // and nvngx_dlssg.dll: up.dlssFg), else FSR. A picked generator that isn't here makes nothing: larp does not swap it
      // for another. A count above the generator's most runs at its most; the setting is kept as saved.)
      const gen = pv('frame_generator'), dlssFg = !!(up.dlss && up.dlssFg), fsrFg = up.fsr !== false, xessFg = !!up.xessFg;
      const runs = gen === 'dlss' || gen === 'fsr' || gen === 'xess' ? gen : dlssFg ? 'dlss' : 'fsr';
      const noDlssFg = 'DLSS frame generation needs an NVIDIA RTX card and its model (nvngx_dlssg.dll) beside larp.exe or the DLSS model.';
      const noFsrFg = 'FSR frame generation needs the fsr folder that comes with LARPSLOP beside larp.exe. Download LARPSLOP again.';
      const noXessFg = 'XeSS frame generation needs libxess_fg.dll and libxell.dll in the xess folder that comes with LARPSLOP. Download LARPSLOP again.';
      const genWhy = runs === 'dlss' ? (dlssFg ? '' : noDlssFg) : runs === 'xess' ? (xessFg ? '' : noXessFg) : (fsrFg ? '' : noFsrFg);
      const fgWhy = upOff ? 'Frame generation needs an upscaler: FSR, DLSS or XeSS.' : genWhy;
      // (XeSS on a card that isn't Intel's: Intel's runtime makes one picture there, xess_fg_developer_guide, Requirements)
      const gpuRow = rowsOf(s.compat).gpu, xessOne = runs === 'xess' && !!(gpuRow && gpuRow.vendorId) && gpuRow.vendorId !== '0x8086';
      const manyWhy = fgWhy || (runs === 'fsr' ? 'FSR makes one picture between frames: 2x at most.'
        : xessOne ? 'XeSS makes one picture between frames on AMD and NVIDIA cards: 2x at most (3x and 4x on Intel Arc).' : '');
      // (a saved count the generator can't make: kept, and said what runs instead)
      const fgNow = pv('frame_generation'), fgOn = fgNow !== 'default' && fgNow !== 'off';
      // Extra switches override the saved choices. pseg shows those values separately.
      const fgOverridden = px.frame_generation || px.frame_generator || px.upscaler;
      const fgRuns = !fgOn || fgOverridden ? '' : fgWhy ? 'Saved at ' + fgNow + '. ' + fgWhy
                   : runs === 'fsr' && fgNow !== '2x' ? 'Saved at ' + fgNow + '. FSR can run at 2x at most.'
                   : xessOne && fgNow !== '2x' ? 'Saved at ' + fgNow + '. XeSS runs at 2x on this card.' : '';
      const fgRunsNote = fgRuns ? '<p class="snote">' + icon('bang') + '<span>' + esc(fgRuns + ' The setting is kept.') + '</span></p>' : '';
      h += pseg('frame_generation', 'Frame generation', [
        ['off', 'Off', ''], ['2x', '2x', 'One picture made between each two frames', fgWhy],
        ['3x', '3x', 'Two pictures between each two frames, by DLSS or XeSS where the card offers it', manyWhy],
        ['4x', '4x', 'Three pictures between each two frames, by DLSS or XeSS where the card offers it', manyWhy],
      ].map((x) => (fgNow === 'default' && x[0] === 'off' ? ['default'].concat(x.slice(1)) : x)),
        small('Makes pictures between the game’s frames: smoother motion, a little more delay. Works best from 40 fps up. ' +
          'FSR supports 2x. DLSS supports up to 4x depending on the card and driver; XeSS 2x on AMD and NVIDIA cards, up to 4x on Intel Arc. ' +
          'F10 changes this in game.') + fgRunsNote);
      // (two generators here, or a generator picked earlier: Automatic stays reachable. XeSS is never Automatic's pick.)
      if ((dlssFg && fsrFg) || xessFg || gen !== 'default' || px.frame_generator) h += pseg('frame_generator', 'Frame generator', [
        ['default', 'Automatic', 'Uses DLSS when available, then FSR'], ['dlss', 'DLSS', '', dlssFg ? '' : noDlssFg], ['fsr', 'FSR', '', fsrFg ? '' : noFsrFg],
        ['xess', 'XeSS', 'Intel XeSS frame generation: its own swap chain, made when the game starts', xessFg ? '' : noXessFg],
      ], small('What makes the pictures between frames. Each works with any upscaler: FSR 4 upscaling with XeSS frame generation is fine. ' +
          'XeSS takes over when the game starts; picked in F10, it waits for the next start.'));
      // (larp turns the game's own TAA off while FSR or DLSS upscales, unless the game's settings set it; on: LARP_KEEP_GAME_TAA=1)
      h += srow('Game’s own anti-aliasing', small('While FSR, DLSS or XeSS upscales the picture, the game’s own anti-aliasing (TAA) is off: the upscaler smooths the edges itself. ' +
        'On: the game’s own runs as well, as in earlier versions.'),
        togHTML(!!set.keepGameTaa, 'Game’s own anti-aliasing', 'data-act="tog" data-set="keepGameTaa"', 'keepGameTaa'));

      // ---- the picture and card memory
      h += '<h4 class="sgrp">Picture and card memory</h4>';
      const vrow = ((s.compat || {}).rows || []).filter((r) => r.id === 'vram')[0], vram = vrow && vrow.gb;
      h += pseg('texture_detail', 'Texture detail', [
        ['full', 'Full', 'The textures the game asks for'], ['1 level down', '1 level down', 'About three quarters less card memory for the nearest textures'],
        ['2 levels down', '2 levels down', 'Coarser still, for cards of 6 GB and less'],
      ].map((x) => (pv('texture_detail') === 'default' && x[0] === 'full' ? ['default'].concat(x.slice(1)) : x)),
        small('Coarser textures take much less of the card’s memory. When the card’s memory fills, the game stutters: lower this' +
          (vram && vram <= 12 ? ' on this ' + vram + ' GB card if it does.' : ' if it does (F9 shows the memory in use).')));
      h += srow('Ray-traced moving shadows', small('Shadows of things that move (people, vehicles), ray-traced as on the console. Off from the start: steadier frames ' +
        'with fewer hitches. The same switch as in the game’s F10 menu.'),
        togHTML(c.movingShadows !== false, 'Ray-traced moving shadows', 'data-act="ctog" data-ctl="rt_dynamic_shadows"' +
          (shWhy ? ' title="' + esc(shWhy) + '"' : ''), 'movingShadows', !!shWhy));
      h += pseg('motion_blur', 'Motion blur', [['default', 'The game’s own'], ['on', 'On'], ['off', 'Off']], small('The blur of fast movement and turns of the camera.'));
      // (gamma: 0 to 30; the game's own is 15)
      const gam = pv('gamma'), gamN = gam === 'default' ? 15 : Number(gam);
      h += srow('<span id="l-gamma">Brightness</span>', small('The picture’s gamma. 15 is the game’s own; lower is darker.'),
        '<span class="range"><input type="range" min="0" max="30" step="1" value="' + gamN + '" data-in="gamma" data-key="gamma" data-dec="0" aria-labelledby="l-gamma"' +
        (shWhy ? ' disabled title="' + esc(shWhy) + '"' : '') + '><output data-out="gamma" aria-hidden="true"></output></span>');
      // (larp's own switch in the game's settings file, the F10 menu's and F7's too; written only while the game is closed)
      h += srow('First-person view', small('The view from the character’s eyes. F7 switches it in the game. The same switch as in the game’s F10 menu.'),
        togHTML(!!c.firstPerson, 'First-person view', 'data-act="ctog" data-ctl="first_person"' + (shWhy ? ' title="' + esc(shWhy) + '"' : ''), 'firstPerson', !!shWhy));

      // ---- the window and the start
      h += '<h4 class="sgrp">Window and start</h4>';
      // (LARP_SKIP_INTRO=1: the intro movie alone, not the logos or the menu's movies)
      h += srow('Skip the intro', small('The game’s intro movie isn’t played: the game starts at its menu.'),
        togHTML(!!set.skipIntro, 'Skip the intro', 'data-act="tog" data-set="skipIntro"', 'skipIntro'));
      // (LARP_STRETCH=1; off, a picture of another shape than the window's is drawn with bars)
      h += srow('Stretch to fill', small('The game’s picture is 16:9. In a window or on a screen of another shape it keeps that shape, with black bars beside it ' +
        'or above and below. On: it is stretched to fill, which distorts it; Native ultrawide draws at the screen’s shape instead.'),
        togHTML(!!set.stretch, 'Stretch to fill', 'data-act="tog" data-set="stretch"', 'stretch'));
      // (LARP_BORDERLESS=1, on unless turned off: the window starts borderless over its monitor; Alt+Enter still switches)
      h += srow('Borderless full screen', small('The game covers your whole screen from the start, without a frame. Off: it opens in a window, no larger than ' +
        'your screen. Either way, Alt+Enter switches between the two.'),
        togHTML(set.borderless !== false, 'Borderless full screen', 'data-act="tog" data-set="borderless"', 'borderless'));
      // (LARP_NO_TEARING=1: a swap chain without tearing and a composed borderless window)
      h += srow('Keep the signal in full screen', small('For screens that go black for a moment, or lose the signal, when the game goes full screen. ' +
        'Frames may come a little later.'),
        togHTML(!!set.noTearing, 'Keep the signal in full screen', 'data-act="tog" data-set="noTearing"', 'noTearing'));
      return h;
    },
    controls: function (s) {
      const c = ctl(s), pc = c.layout !== 'pad';
      // while the game runs: nothing here changes (larp would write over it), and every control says why
      const why = c.running ? RUNNING : '';
      const off = (w) => (w ? ' aria-disabled="true" title="' + esc(w) + '"' + (c.running ? ' aria-describedby="ctl-why"' : '') : '');
      const radio = (seg, now, v, label, w, full) => '<button type="button" role="radio" data-value="' + v + '" data-key="' + seg + '-' + v + '" aria-checked="' + (now === v) +
        '" tabindex="' + (now === v ? 0 : -1) + '"' + (w ? off(w) : full ? ' title="' + full + '"' : '') + '>' + label + '</button>';
      let h = c.running ? '<p class="swhy" id="ctl-why" role="status">' + icon('info') + esc(RUNNING) + '</p>'
                        : '<p class="sintro">The same settings are in the game’s F10 menu, on its Controls and Keys pages.</p>';
      if (c.error) h += '<p class="snote">' + icon('bang') + '<span>' + esc(ctlError(c.error)) + '</span></p>';
      h += '<div class="srow col"><div class="sk"><span class="nm" id="l-kbl">Keyboard layout</span>' +
        small(pc ? 'Separate keys for walking, driving, flying and the map. Map controls stay the same in every vehicle.' : 'Each key is a pad button, on foot and in a vehicle alike.') + '</div>' +
        '<div><div class="seg sm" role="radiogroup" aria-labelledby="l-kbl" data-seg="kbLayout">' + radio('kbl', c.layout, 'pc', 'PC keys and mouse', why) +
        radio('kbl', c.layout, 'pad', 'Pad keys', why) + '</div></div></div>';
      // (a row's name greys only where it does not apply: the mouse's rows while mouse look is off, steering ease with pad keys;
      // while the game runs every control is dimmed instead, and the note at the top says why)
      const noMouse = why || (c.mouseLook ? '' : 'Mouse look is off.');
      h += srow('Mouse look', small('The mouse turns the camera. In the game the pointer is hidden while its window has focus; Alt+Tab lets it go.'),
        togHTML(c.mouseLook, 'Mouse look', 'data-act="ctog" data-ctl="mouse_look"' + (why ? off(why) : ''), 'mouseLook'));
      h += srow('Raw mouse look', small(c.mouseLook ? 'On: the camera turns as far as the mouse moves, with no speed-up or top speed, and stops when the mouse stops. ' +
        'Off: the mouse moves the camera as the right stick does. Menus and the weapon wheel take the mouse as the stick either way.' : 'Mouse look is off.'),
        togHTML(c.rawMouse, 'Raw mouse look', 'data-act="ctog" data-ctl="raw_mouse"' + (noMouse ? off(noMouse) : ''), 'rawMouse'), c.mouseLook ? '' : 'is-off');
      h += srow('<span id="l-sens">Look sensitivity</span>', small(c.mouseLook ? '1.00 is the default.' : 'Mouse look is off.'),
        '<span class="range"><input type="range" min="0.25" max="3" step="0.05" data-in="sens" data-key="sens" aria-labelledby="l-sens"' +
        (noMouse ? ' disabled title="' + esc(noMouse) + '"' : '') + '><output data-out="sens" aria-hidden="true"></output></span>', c.mouseLook ? '' : 'is-off');
      h += srow('Invert vertical look', small(c.mouseLook ? 'Moving the mouse forward looks down.' : 'Mouse look is off.'),
        togHTML(c.invert, 'Invert vertical look', 'data-act="ctog" data-ctl="mouse_invert"' + (noMouse ? off(noMouse) : ''), 'mouseInvert'), c.mouseLook ? '' : 'is-off');
      // steering ease: the PC layout's steer keys in a vehicle
      const noEase = why || (pc ? '' : 'Only with PC keys and mouse.');
      h += '<div class="srow col' + (pc ? '' : ' is-off') + '"><div class="sk"><span class="nm" id="l-ease">Steering ease</span>' +
        small('In a vehicle, Steer left and Steer right turn to full over this time, not at once.' + (pc ? '' : ' Only with PC keys and mouse.')) + '</div>' +
        '<div><div class="seg sm" role="radiogroup" aria-labelledby="l-ease" data-seg="ease">' +
        EASES.map((v) => radio('ease', c.steeringEase, v, v === 'off' ? 'Off' : v + ' ms', noEase)).join('') + '</div></div></div>';
      // throttle ease: the PC layout's throttle key in a vehicle, so a tapped key holds part throttle
      h += '<div class="srow col' + (pc ? '' : ' is-off') + '"><div class="sk"><span class="nm" id="l-tease">Throttle ease</span>' +
        small('In a vehicle, Accelerate builds up to full over this time and falls back as slowly when let go, so tapping it holds part throttle ' +
          '(to keep the revs inside a gauge). Starts from a stop are slower.' + (pc ? '' : ' Only with PC keys and mouse.')) + '</div>' +
        '<div><div class="seg sm" role="radiogroup" aria-labelledby="l-tease" data-seg="tease">' +
        TEASES.map((v) => radio('tease', c.throttleEase, v, v === 'off' ? 'Off' : v + ' ms', noEase)).join('') + '</div></div></div>';
      // the vehicle camera: when the game turns it back behind the vehicle
      h += '<div class="srow col"><div class="sk"><span class="nm" id="l-vcam">Vehicle camera</span>' +
        small('While you drive, the game turns the camera back behind the vehicle. After the mouse: only once the mouse has been still for 1.5 seconds ' +
          '(with raw mouse look). Stays: never, the camera stays where you leave it. Game: as the game does it.') + '</div>' +
        '<div><div class="seg sm" role="radiogroup" aria-labelledby="l-vcam" data-seg="vcam">' +
        VCAM.map((p) => radio('vcam', c.vehicleCamera, p[0], p[1], why)).join('') + '</div></div></div>';
      h += srow('Xbox and PlayStation pads', small('Work too, together with the keyboard and mouse.'), '');
      // button prompts: the pictures of the buttons in the game, chosen as it starts
      h += '<div class="srow col"><div class="sk"><span class="nm" id="l-prompts">Button prompts</span>' +
        small('The buttons the game shows. Automatic: PlayStation symbols when a PlayStation pad is connected as the game starts, ' +
          'your keys (LMB and RMB for the mouse) when no pad is, else Xbox. Takes effect at the next start.') + '</div>' +
        '<div><div class="seg sm" role="radiogroup" aria-labelledby="l-prompts" data-seg="prompts">' +
        PROMPTS.map((p) => radio('prompts', c.prompts, p[0], p[1], why)).join('') + '</div></div></div>';
      if (c.running) capture = null;
      return h + keysHTML(c, why);
    },
    caches: function (s) {
      const c = s.caches || {}, b = s.busy, why = busyWhy(s);
      const clearing = b && b.stage === 'clearing' ? b.what : '';
      const moving = b && b.stage === 'moving';
      let h = moving ? '<p class="swhy" role="status">' + icon('spin', 'spin') + moveText(b) + '</p>'
            : why && !clearing ? '<p class="swhy" role="status">' + icon('info') + esc(why) + '</p>' : '';
      if (c.error) h += '<p class="snote">' + icon('bang') + '<span>' + esc(c.error) + '</span></p>';
      if (c.note) h += '<p class="snote">' + icon('info') + '<span>' + esc(c.note) + '</span></p>';
      if (c.measureError) h += '<p class="snote">' + icon('bang') + '<span>' + esc(c.measureError) + '</span></p>';
      // (old sizes stay on show, dimmed, while they are measured again)
      const size = (x) => (x != null ? '<b class="csize' + (c.measuring ? ' is-stale' : '') + '">' + sizeText(x) + '</b>' : c.measuring ? '<b>Measuring…</b>' : '');
      const clear = (what, act) => sbtn(clearing === what ? 'Clearing…' : 'Clear', act,
        { cls: 'danger', ic: clearing === what ? 'spin' : '', spin: clearing === what,
          why: why || (clearing ? 'Wait until the current job has finished.' : '') || (c.planning ? 'Wait until the new folder has been checked.' : '') });
      h += srow('Pipelines', small('Compiled by the first start for your graphics card and driver, kept for the next starts.'), size(c.pipelines) + clear('pipelines', 'clearPipelines'));
      h += srow('Shaders', small('The game’s shaders, translated by the first start, kept for the next starts.'), size(c.shaders) + clear('shaders', 'clearShaders'));
      // (larp's store of what the game streams, decoded: <cache>\dstorage; it stops growing at its limit, Clear empties it)
      h += srow('Stream cache', small('What the game streams as you play, decoded once and kept, so it loads faster the next time. Safe to clear: nothing is compiled again.'),
        size(c.dstorage) + clear('dstorage', 'clearDstorage'));
      // (the three together, and the drive they are on: free of its size; Refresh measures again)
      const drive = c.driveFree != null ? sizeText(c.driveFree) + ' free' + (c.driveSize != null ? ' of ' + sizeText(c.driveSize) : '') +
        ' on ' + (c.drive ? esc(c.drive) : 'its drive') : '';
      h += srow('All caches', small(drive + (c.measuredAt && !c.measuring ? (drive ? SEP : '') + 'Measured ' + esc(atText(c.measuredAt)) : '')),
        size(c.total) + sbtn(c.measuring ? 'Measuring…' : 'Refresh', 'cacheSizes',
          { cls: 'quiet', ic: c.measuring ? 'spin' : 'refresh', spin: c.measuring, key: 'cache-sizes', why: moving ? 'Wait until the caches have moved.' : '' }));
      // (no switch: larp takes three quarters of the processor threads. Maximum: LARP_PIPELINE_WORKERS = one for every
      // thread, 24 at most. Less memory: LARP_PIPELINE_MEMORY_CAP=1, no more than the PC's memory lets compile at once.
      // A LARP_PIPELINE_WORKERS line in the Extra switches wins over all three)
      const set = s.settings || {}, cmp = set.compileThreads === 'max' || set.compileThreads === 'memory' ? set.compileThreads : 'auto';
      const own = set.compileThreadsOwn || 0, most = set.compileThreadsMost || 0, over = set.compileThreadsExtra || '';
      const radio = (v, label) => '<button type="button" role="radio" data-value="' + v + '" data-key="compileThreads-' + v + '" aria-checked="' + (cmp === v) +
        '" tabindex="' + (cmp === v ? 0 : -1) + '">' + label + '</button>';
      h += '<div class="srow col"><div class="sk"><span class="nm" id="l-cmp">Compile threads</span>' +
        small('How many processor threads compile the pipelines, each taking about 0.5 GB of memory while it does. Automatic: three quarters of them' +
          (own ? ' (' + own + ' here)' : '') + '. Maximum: all of them' + (most ? ' (' + most + ' here)' : '') + '. Less memory: no more than this PC’s memory fits ' +
          '(4 with 16 GB, 6 with 24 GB, 12 with 32 GB), slower. Pick it if the PC runs out of memory or the game closes while compiling.') +
        (over ? '<p class="snote">' + icon('bang') + '<span>The Extra switches (Advanced) set LARP_PIPELINE_WORKERS=' + esc(over) + ': the game uses that instead.</span></p>' : '') +
        '</div><div><div class="seg sm" role="radiogroup" aria-labelledby="l-cmp" data-set="compileThreads">' + radio('memory', 'Less memory') +
        radio('auto', 'Automatic') + radio('max', 'Maximum') + '</div></div></div>';
      h += srow('Keep playing while compiling', small('This can reduce pauses during play. New objects may appear up to 1.5 seconds late while their shaders compile. Turn this off to wait for them.'),
        togHTML(!!set.skipWhileCompiling, 'Keep playing while compiling', 'data-act="tog" data-set="skipWhileCompiling"', 'skipWhileCompiling'));
      // (LARP_DSTORAGE_CACHE_GB: the stream cache takes no more once it holds this much; 256 GB, larp's own, is no switch)
      const dsg = set.dstorageGb || '256', dsOver = set.dstorageGbExtra || '';
      const dsr = (v) => '<button type="button" role="radio" data-value="' + v + '" data-key="dstorageGb-' + v + '" aria-checked="' + (dsg === v) +
        '" tabindex="' + (dsg === v ? 0 : -1) + '">' + v + ' GB</button>';
      h += '<div class="srow col"><div class="sk"><span class="nm" id="l-dsg">Stream cache limit</span>' +
        small('The most the stream cache keeps. Once full it takes no more: a lower limit doesn’t shrink it, clearing it does.') +
        (dsOver ? '<p class="snote">' + icon('bang') + '<span>The Extra switches (Advanced) set LARP_DSTORAGE_CACHE_GB=' + esc(dsOver) + ': the game uses that instead.</span></p>' : '') +
        '</div><div><div class="seg sm" role="radiogroup" aria-labelledby="l-dsg" data-set="dstorageGb">' + dsr('32') + dsr('64') + dsr('128') + dsr('256') + '</div></div></div>';
      const free = (s.paths || {}).cacheFree;
      h += srow('Cache folder', pathHTML((s.paths || {}).cache || '') + small((free != null ? bytesText(free) + ' free on its drive. ' : '') +
          'Move copies the caches to an empty folder, on any drive, checks the copy, then deletes the old one.'),
        sbtn('Open', 'open', { ic: 'out', data: ' data-what="cache"', key: 'open-cache' }) + moveBtn(s), 'col');
      return h;
    },
    advanced: function (s) {
      const set = s.settings || {};
      // ---- what larp sets by itself for this card (catalog.rs: HEAP_FIRST_LANE, HEAP_NONUNIFORM, SKIP_PIPELINES, SIZE_HANDLE)
      const gen = set.cardGen || '', fixes = CARD_FIXES[gen] || [];
      let h = set.hasCompatibility === false ? '' : '<h4 class="sgrp">Performance</h4>';
      const compatibility = !!set.compatibilityMode;
      const why = compatibility
        ? 'Automatic optimizations and their manual overrides are paused. Turn this off to restore them. Your graphics settings stay the same.'
        : 'The engine tunes itself for your PC. Try this mode if you see flickering textures or the game crashes.';
      if (set.hasCompatibility !== false) h += srow('Compatibility mode', small(why + ' Switching modes may rebuild shaders at the next start.'),
        togHTML(compatibility, 'Compatibility mode', 'data-act="tog" data-set="compatibilityMode"', 'compatibilityMode'));
      if (set.hasRx7900Xt || set.rx7900XtTuning) {
        const label = 'RX 7900 XT optimizations';
        const saved = !!set.rx7900XtTuning;
        let help = 'Experimental. Try the XTX shader and memory optimizations on a 20 GB RX 7900 XT. Changing this can rebuild shaders. Turn it off if you see glitches or crashes.';
        if (!set.hasRx7900Xt) help = 'Saved for a 20 GB RX 7900 XT. The PC check hasn’t found one. This setting only applies when the game runs on that card.';
        if (compatibility) help = saved ? 'Paused by Compatibility mode. Turn that mode off to resume.' : 'Turn off Compatibility mode to try this setting.';
        h += srow(label, small(help), togHTML(saved && !compatibility, label,
          'data-act="tog" data-set="rx7900XtTuning"', 'rx7900XtTuning', compatibility));
      }
      if (set.hasSpeedUps) {
        const label = 'Speed-ups';
        let help = 'Faster lighting and probe shaders on AMD cards, and higher game priority while its window is in front. On by default. Turn it off if you see glitches or crashes. Changing this rebuilds a few shaders at the next start.';
        if (compatibility) help = 'Paused by Compatibility mode. Turn that mode off to resume.';
        h += srow(label, small(help), togHTML(!!set.speedUps && !compatibility, label,
          'data-act="tog" data-set="speedUps"', 'speedUps', compatibility));
      }
      h += '<h4 class="sgrp">Your graphics card</h4>';
      h += '<div class="srow col"><div class="sk"><span class="nm">' + esc(CARD_GEN[gen] || 'Fixes for this card') + '</span>' +
        small(fixes.length ? 'larp turns these on by itself for this card. An Extra switch for one of them replaces larp’s own.' :
          gen ? 'larp needs no fixes of its own for this card.' : 'larp needs no fixes of its own for this card, or the PC check hasn’t found it yet.') +
        (fixes.length ? '<ul class="fixes">' + fixes.map((f) => '<li>' + icon('check') + '<span>' + esc(f) + '</span></li>').join('') + '</ul>' : '') + '</div></div>';

      // ---- things to try when something goes wrong (each one switch for every run while on)
      h += '<h4 class="sgrp">Troubleshooting</h4>';
      // (LARP_D3D12_DRED=1 in every run while on; the stage after a card crash offers it for one run)
      h += srow('Crash data', small('If the graphics card stops, the log says which of the game’s work it was on. A little slower: turn it on to find a crash, ' +
        'then off again.'), togHTML(!!set.dred, 'Crash data', 'data-act="tog" data-set="dred"', 'dred'));
      // (LARP_AUDIO_LOCK=1)
      h += srow('Keep the sound in memory', small('For sound that crackles after a long time playing: the game’s sound data stays in memory, up to 1 GB.'),
        togHTML(!!set.audioLock, 'Keep the sound in memory', 'data-act="tog" data-set="audioLock"', 'audioLock'));
      // (LARP_DSP_CONVOLVE=0; LARP_DSP_GAIN)
      h += srow('Phone and TV sound', small('The sound of TVs in the world and of the far side of a phone call. Off: silent, if it crackles.'),
        togHTML(!set.dspConvolveOff, 'Phone and TV sound', 'data-act="tog" data-set="dspConvolveOff" data-invert="1"', 'dspConvolve'));
      const gain = set.dspGain || '1', gr = (v, label) => '<button type="button" role="radio" data-value="' + v + '" data-key="dspGain-' + v + '" aria-checked="' + (gain === v) +
        '" tabindex="' + (gain === v ? 0 : -1) + '"' + (set.dspConvolveOff ? ' aria-disabled="true" title="Phone and TV sound is off."' : '') + '>' + label + '</button>';
      h += '<div class="srow col' + (set.dspConvolveOff ? ' is-off' : '') + '"><div class="sk"><span class="nm" id="l-dspg">Phone and TV loudness</span>' +
        small('Lower it if that sound clips or is too loud.') + '</div><div><div class="seg sm" role="radiogroup" aria-labelledby="l-dspg" data-set="dspGain">' +
        gr('0.5', 'Half') + gr('0.75', 'Lower') + gr('1', 'The game’s own') + gr('1.5', 'Louder') + '</div></div></div>';
      // (LARP_AGILITY=system)
      h += srow('Windows’ own DirectX 12', small('Uses the DirectX 12 that comes with Windows in place of the newer one beside larp.exe. Only to tell whether a crash goes with ' +
        'that one: the game may not start without it.'), togHTML(!!set.agilitySystem, 'Windows’ own DirectX 12', 'data-act="tog" data-set="agilitySystem"', 'agilitySystem'));

      // ---- the Extra switches (the box's text and its note are filled in by fillSettings, so typing is never cut off)
      // Keep manual overrides available without filling the page with developer controls.
      h += '<details class="manual" id="manual-options"><summary data-key="manual-options">Extra switches' +
        '<span id="manual-status"></span></summary>';
      const ins = set.insertable || [];
      h += '<div class="srow col"><div class="sk"><label class="nm" for="set-extra">Manual overrides</label>' +
        small('For testing only. Enter one LARP_NAME=value per line. Remove a line to restore the default. Compatibility mode pauses performance overrides.') + '</div>' +
        '<textarea class="code" id="set-extra" data-in="extra" data-key="extra" spellcheck="false" rows="4" placeholder="LARP_PIPELINE_WORKERS=1" aria-describedby="extra-note"></textarea>' +
        '<p class="snote" id="extra-note" role="status" hidden></p><div>' + sbtn('Find a switch', 'findSwitch', { ic: 'search' }) + '</div>' +
        (ins.length ? '<label class="ins"><span>Quick picks</span><select data-in="insert" data-key="insert" aria-label="Add a switch to the box">' +
          '<option value="">Choose one…</option>' + ins.map((i) => '<option value="' + esc(i.line) + '">' + esc(i.line) + ' — ' + esc(i.say) + '</option>').join('') +
          '</select></label>' : '') + '</div></details>';
      return h;
    },
    about: function (s) {
      const u = s.update || {};
      return '<div class="about"><p class="about-name">LARP<span class="thin">SLOP</span></p>' +
        '<p class="about-say">Runs your own Xbox Series X copy of the game on Windows. No game files come with it.</p></div>' +
        srow('Version', updNote(s), '<b>' + esc(s.version || '') + '</b>' + updButton(s)) +
        srow('Automatic updates', small(u.cant === 'private' ? 'This private test copy stays on its current build. Its settings, saves and cache are in TestProfile beside the launcher.'
          : u.cant === 'source' ? 'This LARPSLOP is built from the source: git updates it.'
          : u.cant === 'readonly' ? 'Windows doesn’t let LARPSLOP write in its folder, so a new version is only said here. Move the folder somewhere of your own, such as your Documents.'
          : u.cant === 'renamed' ? 'This launcher’s file isn’t called larpslop.exe, so a new version is only said here. Name it larpslop.exe again to have it updated.'
          : 'Looks for a new version at each start, downloads it and puts it in at the next start. Only a version signed with LARPSLOP’s key is installed.'),
          togHTML(!!u.auto && !u.cant, 'Automatic updates', 'data-act="tog" data-set="autoUpdate"', 'autoUpdate', !!u.cant)) +
        (u.cant === 'private' ? '' : srow('What’s new', small('This version’s release notes' + (u.currentNotes ? '.' : ', on its page.')),
          sbtn('What’s new in ' + (s.version || ''), 'whatsNew', { ic: u.currentNotes ? 'info' : 'out', key: 'whats-new' }))) +
        srow('Like LARPSLOP?', small('A star on GitHub helps other players find it.'), sbtn('Star on GitHub', 'star', { ic: 'star', key: 'star-about' })) +
        srow('Made by', '', '<b>The LARPSLOP contributors</b>') +
        srow('License', small('Free software.'), '<b>GNU GPL 3.0 or later</b>') +
        srow('Logs folder', '', sbtn('Open', 'open', { ic: 'out', data: ' data-what="logs"', key: 'open-logs' }));
    },
  };

  // the Version row's note: where updates are, in one line, and what went wrong under it
  function updNote(s) {
    const u = s.update || {}, v = esc(u.version || '');
    let t;
    if (u.applying) t = 'Putting ' + v + ' in place…';
    else if (u.stage === 'downloading') t = 'Downloading ' + v + (u.of ? ': ' + Math.floor((100 * u.got) / u.of) + ' %' : '…');
    else if (u.stage === 'ready') t = v + ' is downloaded and checked.' + (u.auto ? ' It goes in at the next start, or now.' : '');
    else if (u.stage === 'available') t = v + ' is out.' + (u.cant === 'source' ? ' Pull it with git.' : ' Download it from its page.');
    else if (u.stage === 'checking') t = 'Looking for a new version…';
    else if (u.stage === 'newest') t = 'The newest version' + (u.checked ? ', checked ' + atText(u.checked) : '') + '.';
    else if (u.stage === 'error') t = '';
    else t = u.cant === 'source' ? '' : u.auto ? 'Looks for a new version at each start.' : 'Automatic updates are off.';
    if (u.unsigned) t += (t ? ' ' : '') + esc(u.unsigned) + ' is on the releases page, but not signed with LARPSLOP’s key, so it isn’t installed.';
    const err = u.error ? '<p class="snote">' + icon('bang') + '<span>' + (u.stage === 'error' ? 'Couldn’t update: ' : 'Not updated: ') + esc(u.error) + '.</span></p>' : '';
    return small(t) + err;
  }
  function updButton(s) {
    const u = s.update || {};
    if (u.cant === 'selftest' || u.cant === 'private') return '';
    if (u.applying) return sbtn('Updating…', 'none', { ic: 'spin', spin: true, why: 'Putting the new version in place.', key: 'upd-act' });
    if (u.stage === 'ready') return sbtn('Restart and update', 'update', { ic: 'refresh', key: 'upd-act', why: gameOn(s) ? 'Wait until the game has closed.' : busyWhy(s) });
    if (u.stage === 'available') return sbtn('Open its page', 'updPage', { ic: 'out', key: 'upd-act' });
    if (u.stage === 'checking' || u.stage === 'downloading') return sbtn(u.stage === 'checking' ? 'Checking…' : 'Downloading…', 'none', { ic: 'spin', spin: true, why: 'Working on it.', key: 'upd-act' });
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
  // the button prompts' values in the settings file, and their names here
  const PROMPTS = [['auto', 'Automatic'], ['xbox', 'Xbox'], ['playstation', 'PlayStation'], ['keys', 'Keyboard']];
  // the vehicle camera's values in the settings file (vehicle_auto_center), and their names here
  const VCAM = [['auto', 'After the mouse'], ['off', 'Stays'], ['on', 'Game']];
  // KeyboardEvent.code -> larp's key name (Controls.cs BrowserCodes: the build's self-check compares the two). Escape
  // cancels a capture; any other code is not taken.
  const CODE = (() => {
    const m = { Enter: 'Enter', NumpadEnter: 'Enter', Tab: 'Tab', Backspace: 'Backspace', Space: 'Space', ArrowUp: 'Up', ArrowDown: 'Down', ArrowLeft: 'Left',
                ArrowRight: 'Right', ShiftLeft: 'Shift', ShiftRight: 'RShift', ControlLeft: 'Ctrl', ControlRight: 'RCtrl', AltLeft: 'Alt', AltRight: 'RAlt',
                CapsLock: 'CapsLock', Insert: 'Insert', Delete: 'Delete', Home: 'Home', End: 'End', PageUp: 'PageUp', PageDown: 'PageDown',
                NumpadMultiply: 'NumMultiply', NumpadAdd: 'NumAdd', NumpadSubtract: 'NumSubtract', NumpadDecimal: 'NumDecimal', NumpadDivide: 'NumDivide',
                Semicolon: 'Semicolon', Equal: 'Equals', Comma: 'Comma', Minus: 'Minus', Period: 'Period', Slash: 'Slash', Backquote: 'Backquote',
                BracketLeft: 'LBracket', Backslash: 'Backslash', BracketRight: 'RBracket', Quote: 'Quote', IntlBackslash: 'IntlBackslash' };
    for (let i = 0; i < 26; i++) { const l = String.fromCharCode(65 + i); m['Key' + l] = l; }
    for (let i = 0; i < 10; i++) { m['Digit' + i] = String(i); m['Numpad' + i] = 'Num' + i; }
    for (let i = 1; i <= 12; i++) if (i !== 9 && i !== 10) m['F' + i] = 'F' + i;
    return m;
  })();
  const MOUSE = ['LMB', 'MMB', 'RMB', 'Mouse4', 'Mouse5'];          // MouseEvent.button 0 to 4
  // the keys refused, and why (the rest that have no name: NOT_TAKEN)
  const WINDOWS_KEY = 'The Windows key is Windows’ own.';
  const REFUSED = { F9: 'F9 shows LARPSLOP’s performance panel in the game.', F10: 'F10 is LARPSLOP’s settings menu in the game.',
                    MetaLeft: WINDOWS_KEY, MetaRight: WINDOWS_KEY, OSLeft: WINDOWS_KEY, OSRight: WINDOWS_KEY };
  const NOT_TAKEN = 'LARPSLOP can’t use that key.';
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
                              actions: [], shown: {}, running: false,
                              error: null, read: 0 },
                            (s && s.controls) || {});
    if (pending && pending.read !== c.read) pending = null;
    c.actions = c.actions.map((a) => (pending && a.id === pending.id ? Object.assign({}, a, { keys: pending.keys }) : a));
    return c;
  }
  function ctlError(e) {
    return e.kind === 'read' ? 'Couldn’t read the game’s settings file, so the defaults are shown: ' + e.detail
                             : 'Couldn’t save the change: ' + e.detail;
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
        (also.length ? '<small class="kc">also ' + also.join(SEP) + '</small>' : '') + '</span>' +
        '<button class="kb" type="button" data-act="capture" data-id="' + a.id + '" data-key="key-' + a.id + '" aria-label="' +
        esc(a.label + ': ' + (cap ? (adding ? 'press a key to add' : 'press the new key') : keysSaid(c, a.keys) + '. Change')) + '"' + (cap ? ' aria-describedby="khint"' : off) + '>' +
        (cap ? (adding ? keys : '') + '<span class="kwait">' + (adding ? 'and…' : 'Press a key…') + '</span>' : keys) + '</button><span class="kd">' +
        // (another key for it, up to three: both work)
        (!cap && a.keys.length && a.keys.length < KEYS_MOST ? '<button class="ib" type="button" data-act="keyAdd" data-id="' + a.id + '" data-key="keyadd-' + a.id + '" aria-label="' +
          esc(a.label + ': add another key') + '"' + (off || ' title="Add another key"') + '>' + icon('plus') + '</button>' : '') +
        (!cap && !sameKeys(a.keys, a.def) ? '<button class="ib" type="button" data-act="keyDefault" data-id="' + a.id + '" data-key="keydef-' + a.id + '" aria-label="' +
          esc(a.label + ': back to ' + back) + '"' + (off || ' title="Back to ' + esc(back) + '"') + '>' + icon('undo') + '</button>' : '') + '</span></div>';
      if (cap) h += '<p class="khint" id="khint" role="status">' + (capture.note ? icon('bang') + '<span>' + esc(capture.note) + '</span>'
          : '<span>' + (adding ? 'The key pressed is added to ' + esc(keysSaid(c, a.keys)) + '. ' : '') + 'Mouse buttons and the wheel count on this box. Esc cancels.</span>') +
        (a.keys.length ? '<button class="btn sm quiet" type="button" data-act="keyNone" data-id="' + a.id + '" data-key="keynone-' + a.id + '">No key</button>' : '') + '</p>';
      return h;
    };
    const changed = list.some((a) => !sameKeys(a.keys, a.def));
    const sw = (c.actions.filter((a) => a.id === 'switch_mode')[0] || { keys: [] }).keys;
    const note = 'Choose one, then press the new key or mouse button.' +
      (layout === 'pc' && sw.length ? ' ' + sw.map((k) => keyName(c, k)).join(' or ') + ' switches between the keys on foot and in a vehicle.' : '');
    let h = srow('Keys', small(esc(note)), sbtn('Reset all keys', 'keysDefault', { cls: 'quiet', ic: 'undo', why: why || (changed ? '' : 'Every key is at its default.') }), 'keys-h');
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
    if (add && a) keys = a.keys.indexOf(name) >= 0 ? a.keys.slice() : a.keys.concat([name]).slice(0, KEYS_MOST);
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
    e.preventDefault();
    e.stopImmediatePropagation();
    if (!modal.hidden) { capture = null; return; }
    if (e.repeat) return;
    if (e.code === 'Escape') { clearTimeout(ctrlTimer); ctrlTimer = 0; endCapture(true); return; }
    // (AltGr comes as a left Ctrl then a right Alt, at once: a left Ctrl waits a moment for the right Alt)
    if (e.code === 'ControlLeft') { swallowUp = e.code; clearTimeout(ctrlTimer); ctrlTimer = setTimeout(() => { if (capture) bind('Ctrl'); }, 40); return; }
    const name = CODE[e.code];
    if (name) { swallowUp = e.code; bind(name); return; }
    refuse(REFUSED[e.code] || NOT_TAKEN);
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
    if (MOUSE[e.button]) bind(MOUSE[e.button]); else refuse(NOT_TAKEN);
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
      title: 'Reset all keys?', lead: 'Every key in the ' + (pad ? 'pad keys' : 'PC keys and mouse') + ' list goes back to its default.',
      yes: 'Reset all keys', no: 'Cancel', onYes: () => setting('keysDefault', pad ? 'pad' : 'pc'),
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
      edits.set(key, { value, timer: setTimeout(() => commitSlider(key), 250) });
    };
    BLURS[key] = () => commitSlider(key);
  });
  document.addEventListener('change', (e) => commitSlider(e.target.dataset.in));

  // the values a player edits in place: set from the state only while they are not being edited
  let extraTimer = 0;
  function fillSettings(pane, s) {
    const set = s.settings || {};
    const sens = $('[data-in="sens"]', pane);
    if (sens) { if (document.activeElement !== sens && !edits.has('sens')) sens.value = ctl(s).sensitivity; rangeOut(sens); }
    const ks = $('[data-in="ksearch"]', pane);
    if (ks) { if (document.activeElement !== ks) ks.value = kq; keyFilter(pane); }
    // (the picture's sliders: the file's value, its default where it says none)
    const pic = ctl(s).picture || {};
    const sharp = $('[data-in="sharp"]', pane);
    if (sharp) { const v = pic.upscaler_sharpening; if (document.activeElement !== sharp && !edits.has('sharp')) sharp.value = !v || v === 'default' || v === 'off' ? 0 : v; rangeOut(sharp); }
    const gam = $('[data-in="gamma"]', pane);
    if (gam) { const v = pic.gamma; if (document.activeElement !== gam && !edits.has('gamma')) gam.value = !v || v === 'default' ? 15 : v; rangeOut(gam); }
    const box = $('[data-in="extra"]', pane);
    if (box) {
      if (document.activeElement !== box && !extraTimer) box.value = set.extra || '';
      const status = $('#manual-status', pane);
      const lines = (set.extra || '').split('\n').filter((line) => line.trim() && !line.trim().startsWith('#'));
      status.textContent = lines.length ? plural(lines.length, 'saved override', 'saved overrides') : 'Optional';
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
      $('#switch-warn').textContent = !e ? '' : (e.rebuild ? 'Changing this switch rebuilds the shader cache at the next start. ' : '') +
        (e.tuned && S.settings.compatibilityMode ? 'Compatibility mode pauses this switch.' : '');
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
        '<p class="dlg-note" id="switch-info"></p><p class="snote" id="switch-warn"></p>' +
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

  // Search the same labels the player sees, including controls from the selected layout.
  const labels = '.srow .nm, .krow .kl, .manual summary';
  function settingsResults(s, query) {
    const words = query.toLowerCase().split(/\s+/), template = document.createElement('template');
    let html = '';
    for (const [id, name] of CATS) {
      template.innerHTML = PANES[id](s);
      $$(labels, template.content).forEach((node, i) => {
        const title = node.textContent.trim(), row = node.closest('.srow, .krow');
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
  function renderSettings(body, s) {
    if (!body.__built) {
      $('.dh-tools', DRAWERS.settings.el).innerHTML = '<label class="ksearch settings-search">' + icon('search') +
        '<input type="search" data-in="settingsSearch" aria-label="Find a setting" placeholder="Find a setting" title="Ctrl+F"></label>';
      body.innerHTML = '<div class="sbody"><nav class="snav" aria-label="Settings categories"></nav><div class="spane" role="region" aria-labelledby="sp-h">' +
        '<h3 class="sr" id="sp-h"></h3><div class="spane-in"></div><p class="saved" role="status" aria-live="polite"></p></div></div>';
      body.__built = true;
    }
    patch($('.snav', body), CATS.map((c) => '<button type="button" data-act="cat" data-cat="' + c[0] + '" data-key="cat-' + c[0] + '" aria-current="' + (c[0] === cat) + '"' +
      (c[0] === cat ? ' tabindex="0"' : ' tabindex="-1"') + '>' + icon(c[2]) + c[1] + '</button>').join(''));
    $('#sp-h', body).textContent = CATS.filter((c) => c[0] === cat)[0][1];
    const pane = $('.spane-in', body);
    const query = $('[data-in="settingsSearch"]').value.trim();
    if (query) {
      $('#sp-h', body).textContent = 'Search results';
      patch(pane, settingsResults(s, query));
      return;
    }
    const before = $('#manual-options', pane);
    const expanded = before ? before.open : !!((s.settings || {}).extra || '').trim();
    const reset = RESET[cat] ? '<div class="reset-row">' + sbtn('Reset ' + CATS.find((c) => c[0] === cat)[1] + ' settings', 'resetCategory',
      { cls: 'quiet', why: busyWhy(s) }) + '</div>' : '';
    if (patch(pane, (s.settingsError ? '<p class="snote">' + esc(s.settingsError) + '</p>' : '') + PANES[cat](s) + reset)) {
      const manual = $('#manual-options', pane);
      if (manual) manual.open = expanded;
      requestAnimationFrame(() => fitPaths(pane));
    }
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
    width: 'wide',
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
      if (e.ctrlKey && e.key.toLowerCase() === 'f') { e.preventDefault(); q.focus(); q.select(); return true; }
      if (e.key === 'Escape' && q.value) { e.preventDefault(); q.value = ''; INPUTS.settingsSearch(); q.focus(); return true; }
      if (e.target === q && e.key === 'Enter') { e.preventDefault(); const hit = $('.setting-hit'); if (hit) hit.click(); return true; }
      const b = e.target.closest && e.target.closest('.snav button');
      if (!b) return false;
      const ids = CATS.map((c) => c[0]), i = ids.indexOf(b.dataset.cat);
      const j = e.key === 'ArrowDown' ? i + 1 : e.key === 'ArrowUp' ? i - 1 : e.key === 'Home' ? 0 : e.key === 'End' ? ids.length - 1 : null;
      if (j == null) return false;
      e.preventDefault();
      showCat(ids[(j + ids.length) % ids.length], true);
      return true;
    },
  });

  // ---------------------------------------------------------------- the Log

  const ROW = 20;                          // px per line (app.css .ln)
  const L = { id: null, auto: true, lines: [], lv: [], counts: [0, 0, 0], filter: 'all', rows: [], q: '', hits: [], hit: -1,
              follow: true, maxLen: 0, unseen: 0, loaded: false, charW: 7.6, foot: '' };
  // (larp's own fatal lines carry no level: its crash reports, a host GPU failure, the commit limit, main's Error:)
  const reWarn = /\b(WARN|WARNING)\b|\bwarning:/,
        reErr = /\b(ERROR|FATAL)\b|\berror:|panicked at|\bpanic\b|\blarp: (?:unhandled exception|host GPU failure|Windows commit limit)|^\s*Error: /;
  const level = (t) => (reErr.test(t) ? 2 : reWarn.test(t) ? 1 : 0);
  const passes = (i) => L.filter === 'all' || (L.filter === 'warn' ? L.lv[i] >= 1 : L.lv[i] === 2);

  // how a session ended, in a few words; why, shorter than the home screen says it
  const HOW = { running: 'playing now', closed: 'closed normally', stopped: 'you stopped it', crashed: 'ended with an error',
                failed: 'didn’t start', unknown: 'end not recorded' };
  const CAUSE_SHORT = {
    'cpu': 'processor lacks instructions', 'vcrt': 'Visual C++ runtime missing', 'os': 'Windows too old', 'gpu-removed': 'graphics card stopped',
    'commit': 'Windows ran out of memory', 'version': 'a different version', 'files': 'shader-replace unreadable', 'driver': 'graphics driver crashed',
    'title': 'the game’s code crashed', 'self': 'a bug in larp.exe', 'panic': 'a bug in larp.exe', 'abort': 'an internal error',
    'error': 'stopped on an error', 'oldgpu': 'no enhanced barriers', 'nodevice': 'no DirectX 12 device', 'nomesh': 'no mesh shaders',
  };
  function sessionById(id) { return ((S && S.sessions) || []).filter((x) => x.id === id)[0] || null; }
  const isLive = (x) => !!x && x.how === 'running';
  // (a running one in whole minutes gone, as its clock shows them: 41:31 is 41 min)
  const sesLen = (x) => (x.how === 'running' ? Math.floor(since(x.start) / 60) + ' min' : x.seconds != null ? mins(x.seconds) : '');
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
    const first = (s.sessions || [])[0];
    return first ? first.id : null;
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
      const m = [sesLen(x), HOW[x.how] || x.how || ''].filter(Boolean).map(esc).join(SEP);
      if (x.cause && CAUSE_SHORT[x.cause.id]) { ex = CAUSE_SHORT[x.cause.id]; bad = true; }
      else if (x.stats) ex = fps(x.stats.fpsAvg) + ' fps on average';
      return '<li class="ses" role="option" data-act="logPick" data-id="' + esc(x.id) + '" data-key="ses-' + esc(x.id) + '" aria-selected="' + sel + '" tabindex="' +
        (sel || (!L.id && i === 0) ? 0 : -1) + '"><span class="d ' + sesMark(x) + '"></span><span class="t">' + esc(t) + '</span><span class="m">' + m + '</span>' +
        (ex ? '<span class="x' + (bad ? ' is-bad' : '') + '">' + esc(ex) + '</span>' : '') + '</li>';
    }).join('') + own;
  }
  const LAUNCHER_LOG = 'launcher.log';

  function logHeadHTML() {
    const x = sessionById(L.id);
    const acts = '<div class="lh-act">' +
      '<button class="btn sm" type="button" data-act="logCopy" data-key="logCopy"' + (L.rows.length ? '' : ' aria-disabled="true" title="No lines are shown."') + '>' + icon('copy') + 'Copy</button>' +
      (L.id === LAUNCHER_LOG ? '' : '<button class="btn sm" type="button" data-act="copySummary" data-key="logSummary" data-id="' + esc(L.id || '') + '"' +
        (L.id ? ' title="A few lines on this session for the chat or a bug report, your names and folders taken out"' : ' aria-disabled="true" title="There is no log yet."') + '>' +
        icon('copy') + '<span>Summary</span></button>') +
      '<button class="btn sm" type="button" data-act="export" data-key="logExport" data-id="' + esc(L.id || '') + '"' + (L.id ? '' : ' aria-disabled="true" title="There is no log yet."') + '>' + icon('down') + 'Export</button></div>';
    if (!L.id) return '<div class="lh-t"><h3 id="lh-t">No sessions yet</h3></div>';
    let title = L.id === LAUNCHER_LOG ? 'Launcher log' : 'Log';
    const meta = [];
    let fig = '', cause = '', ran = '';
    if (L.id === LAUNCHER_LOG) meta.push('LARPSLOP’s own: updates, the PC check, every Play');
    if (x) {
      title = whenText(x.start);
      const len = sesLen(x);
      if (len) meta.push(len);
      meta.push(HOW[x.how] || x.how || '');
      if (x.dred) meta.push('crash data on');
      ran = runHTML(x);
      if (x.stats) {
        const st = x.stats, ms = (v) => '<span class="n">' + (Math.round(v * 10) / 10) + ' ms</span>';
        // the pacing: the frame times' median and 99th percentile (larp measures them in 5 s windows: the median window's,
        // not percentiles over the whole session), the longest gap in the session, draws dropped for a pipeline not made yet
        const pace = [];
        if (st.median != null) pace.push('median ' + ms(st.median));
        if (st.p99 != null) pace.push('99th percentile ' + ms(st.p99));
        if (st.longest != null) pace.push('longest ' + ms(st.longest) + ' in the session');
        if (st.droppedPct) pace.push('<span class="n">' + Math.round(st.droppedPct) + ' %</span> with draws skipped');
        const mem = cardMemText(st);
        fig = '<p class="lh-fig"><span class="n">' + fps(st.fpsAvg) + ' fps</span> on average' + SEP + '<span class="n">' + Math.round(st.atCapPct) + ' %</span> of the time at the ' +
          (st.cap || 30) + ' fps cap</p>' + (pace.length ? '<p class="lh-fig lh-pace" title="' + esc(WINDOWS_NOTE) + '">Frame times' +
          (st.median != null || st.p99 != null ? ' (typical 5 s window)' : '') + ': ' + pace.join(SEP) + '</p>' : '') +
          (mem ? '<p class="lh-fig lh-pace">' + esc(mem) + '</p>' : '');
      }
      if (x.cause || x.how === 'crashed' || x.how === 'failed') {
        const w = sessionCause(x);
        cause = '<div class="cause sm">' + icon('x') + '<p class="say' + (w.clamp ? ' clamp' : '') + '">' + esc(w.say) +
          (w.vcrt ? '<button class="btn sm" type="button" data-act="vcredist" data-key="vcredist">' + icon('out') + 'Get it</button>' : '') + '</p>' +
          (w.det.length ? '<p class="det">' + w.det.map(esc).join(SEP) + '</p>' : '') +
          '<p class="cause-more"><button class="btn sm quiet" type="button" data-act="crashDetails" data-key="log-crash-details" data-id="' + esc(x.id) + '">' +
          icon('chevR') + '<span>What happened and what to try</span></button></p></div>';
      }
    }
    if (L.loaded || L.lines.length) meta.push(plural(L.lines.length, 'line', 'lines'));
    return '<div class="lh-t"><h3 id="lh-t">' + esc(title) + '</h3><p class="lh-meta">' + meta.filter(Boolean).map(esc).join(SEP) + '</p>' + ran + fig + cause + '</div>' + acts;
  }

  // larp's frame times come in 5 s windows (one line each): a session's median and 99th percentile are the median of
  // the windows' own, a typical window's figures; the longest is the session's
  const WINDOWS_NOTE = 'larp measures frame times in 5-second windows. The median and 99th percentile are the median of the windows’ own figures ' +
    '(a typical window), not percentiles over the whole session. The longest is the longest in the whole session.';
  const CONSOLE_NAME = { 'series-x': 'Series X', 'series-s': 'Series S' };

  // What a session ran with, under its title: its LARPSLOP and game versions (x.run, from its log's first lines; a log
  // from a launcher that did not record the game's version says so)
  function runHTML(x) {
    const r = x && x.run;
    if (!r) return '';
    const bits = [];
    if (r.launcher) bits.push('LARPSLOP ' + r.launcher);
    bits.push(r.recorded ? (r.game ? 'game ' + r.game : 'game version unknown') : 'game version not recorded');
    if (r.console) bits.push(CONSOLE_NAME[r.console] || r.console);
    if (x.fsr) bits.push(x.fsr);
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
    if (list.length < 2) { footSay('Comparing needs two finished sessions in the list.', 4000); return; }
    cmpIds = cmpIds.filter((id) => ids.indexOf(id) >= 0);
    if (cmpIds.length < 2) {
      // the session on show and the one before it (else the two newest)
      const i = Math.max(0, ids.indexOf(L.id)), j = i + 1 < ids.length ? i + 1 : i - 1;
      cmpIds = [ids[i], ids[j]];
    }
    const dlgEl = $('.dialog', modal);
    const done = () => dlgEl.classList.remove('is-cmp');
    dialog({
      title: 'Compare sessions',
      lead: 'Pick two to four sessions. Each column shows the launch settings and changes from the oldest session.',
      body: '<div class="cmp-pick" role="group" aria-label="Sessions to compare">' + cmpPickHTML(list) + '</div><div class="cmp-out">' + cmpTableHTML() + '</div>',
      wide: true, no: 'Close', onNo: done, onYes: done,
      onOpen: () => dlgEl.classList.add('is-cmp'),
    });
  }

  function cmpPickHTML(list) {
    return list.map((x) => {
      const on = cmpIds.indexOf(x.id) >= 0, full = !on && cmpIds.length >= CMP_MOST;
      return '<button type="button" class="cmp-ses" role="checkbox" aria-checked="' + on + '" data-act="cmpPick" data-id="' + esc(x.id) + '" data-key="cmp-' + esc(x.id) + '"' +
        (full ? ' aria-disabled="true" title="Four at most: take one off first"' : '') + '><span class="d ' + sesMark(x) + '"></span><b>' + esc(whenText(x.start)) + '</b><small>' +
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
    const m = {};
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
          if (dv !== 0) delta = ' <small class="cmp-d ' + ((dv > 0) === up ? 'is-better' : 'is-worse') + '">' + (dv > 0 ? '+' : '−') + Math.abs(dv) + '</small>';
        }
        return '<td><span class="n">' + round(v, d) + (unit ? ' ' + unit : '') + '</span>' + delta + '</td>';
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
      metric('Median frame, typical 5 s', (s) => s.median, 'ms', 1, false, WINDOWS_NOTE),
      metric('99th percentile, typical 5 s', (s) => s.p99, 'ms', 1, false, WINDOWS_NOTE),
      metric('Longest frame', (s) => s.longest, 'ms', 1, false, 'The longest time between two frames in the whole session.'),
      metric('Time with draws skipped', (s) => s.droppedPct, '%', 1, false),
      metric('Card memory, most in use', (s) => (s.cardMbPeak == null ? null : s.cardMbPeak / 1024), 'GB', 1, false),
      text('Card memory over its budget', (x) => {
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
    add(text('Card', (x) => (x.stats && x.stats.card) || null, 'not known'));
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
      (older ? '<p class="dlg-note">Sessions from launchers before this one didn’t record the game’s version or settings: they say “not recorded”.</p>' : '') + '</div>';
  }

  function logSkeleton() {
    const radio = (v, label, on) => '<button type="button" role="radio" data-value="' + v + '" aria-checked="' + on + '" tabindex="' + (on ? 0 : -1) + '">' + label + '<span class="ct" data-ct="' + v + '"></span></button>';
    return '<div class="lbody">' +
      '<div class="lside"><h3 class="lside-h" id="ls-h">Sessions</h3><ul class="sess" role="listbox" aria-labelledby="ls-h"></ul>' +
        '<button class="btn sm quiet" type="button" data-act="open" data-what="logs" data-key="open-logs">' + icon('folder') + 'Open the logs folder</button>' +
        '<button class="btn sm quiet" type="button" data-act="logCompare" data-key="log-compare" title="Two to four sessions side by side: their figures and what each ran with">' +
          icon('sliders') + 'Compare sessions</button></div>' +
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
        '<footer class="lfoot"><span class="lcount" aria-live="polite"></span><button class="btn sm" type="button" data-act="jump" hidden></button></footer>' +
      '</section></div>';
  }

  const logBox = () => DRAWERS.log.body;
  function renderLog(body, s) {
    if (!body.__built) {
      body.innerHTML = logSkeleton();
      body.__built = true;
      const v = $('.lview', body);
      v.addEventListener('scroll', onLogScroll, { passive: true });
      // the width of one character of the log's type, for its sideways scroll
      const probe = document.createElement('span');
      probe.className = 'ln-t';
      probe.style.cssText = 'position:absolute;visibility:hidden;white-space:pre';
      probe.textContent = '0000000000';
      $('.lrows', body).appendChild(probe);
      requestAnimationFrame(() => { const w = probe.getBoundingClientRect().width / 10; if (w > 0) L.charW = w; probe.remove(); });
    }
    if (L.auto) { const a = autoId(s); if (a && a !== L.id) pick(a, true); }
    patch($('.sess', body), sessHTML(s));
    patch($('.lhead', body), logHeadHTML());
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
    j.innerHTML = icon('down') + plural(L.unseen, 'new line', 'new lines');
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
        if (q && t.toLowerCase().indexOf(q) >= 0) L.hits.push(L.rows.length - 1);
      }
    });
    if (m.end) L.loaded = true;
    if (!L.follow) L.unseen += shown;
    if (L.q && L.hit < 0 && L.hits.length) L.hit = 0;
    if (openId !== 'log') return;
    patch($('.lhead', logBox()), logHeadHTML());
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
    if (q) for (let r = 0; r < L.rows.length; r++) if (L.lines[L.rows[r]].toLowerCase().indexOf(q) >= 0) L.hits.push(r);
    L.hit = L.hits.length ? 0 : -1;
    if (openId === 'log') { patch($('.lhead', logBox()), logHeadHTML()); logTools(); }
    if (L.hit >= 0) goHit(0); else drawLog(L.follow);
  }
  function goHit(d) {
    if (!L.hits.length) return;
    L.hit = (L.hit + d + L.hits.length) % L.hits.length;
    if (L.follow) { L.follow = false; followUi(); }
    const v = $('.lview', logBox());
    toBottom = false;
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

  // the lines: only those in view (and 15 either side) are in the page, the rest is a tall empty box
  let programmatic = false, drawQueued = false, toBottom = false;
  function scrollTo_(v, y) {
    y = Math.max(0, Math.min(y, v.scrollHeight - v.clientHeight));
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
    spacer.style.height = L.rows.length * ROW + 'px';
    spacer.style.width = Math.ceil((gutter + 3 + L.maxLen) * L.charW + 48) + 'px';
    spacer.style.setProperty('--gutter', (gutter + 2) + 'ch');
    if (bottom && L.follow) scrollTo_(v, v.scrollHeight);
    const top = v.scrollTop, H = v.clientHeight || 600;
    const first = Math.max(0, Math.floor(top / ROW) - 15), last = Math.min(L.rows.length, Math.ceil((top + H) / ROW) + 15);
    rowsEl.style.transform = 'translateY(' + first * ROW + 'px)';
    const q = L.q, ql = q.toLowerCase(), cur = L.hit >= 0 ? L.hits[L.hit] : -1;
    const frag = document.createDocumentFragment();
    for (let r = first; r < last; r++) {
      const i = L.rows[r], t = shortStamp(L.lines[i]);
      const div = document.createElement('div');
      div.className = 'ln' + (r === cur ? ' is-hit' : '');
      if (L.lv[i]) div.dataset.lv = L.lv[i];
      if (t.charAt(0) === '#' || t.charAt(0) === '>') div.dataset.meta = '';
      const num = document.createElement('span'); num.className = 'ln-n'; num.textContent = i + 1;
      const txt = document.createElement('span'); txt.className = 'ln-t';
      if (ql) {
        const low = t.toLowerCase();
        let at = 0, k;
        while ((k = low.indexOf(ql, at)) >= 0) {
          if (k > at) txt.appendChild(document.createTextNode(t.slice(at, k)));
          const mk = document.createElement('mark'); mk.textContent = t.slice(k, k + q.length); txt.appendChild(mk);
          at = k + q.length;
        }
        if (at < t.length) txt.appendChild(document.createTextNode(t.slice(at)));
      } else txt.textContent = t;
      div.appendChild(num); div.appendChild(txt);
      frag.appendChild(div);
    }
    rowsEl.textContent = '';
    rowsEl.appendChild(frag);
    const empty = $('.lempty', box);
    let msg = '';
    if (!L.id) msg = 'Each time you play, its log shows up here.';
    else if (L.gone) msg = 'This log is no longer in the logs folder.';
    else if (L.loaded && !L.lines.length) msg = 'This log is empty.';
    else if (L.loaded && !L.rows.length) msg = L.filter === 'warn' ? 'No warnings or errors in this log.' : 'No errors in this log.';
    else if (!L.loaded && !L.lines.length) msg = 'Reading the log…';
    empty.hidden = !msg;
    empty.textContent = msg;
  }
  // On screen a line's stamp is its local time (19:13:40), the day being in the header; copy and export keep the line.
  const reStamp = /^(\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d(?:\.\d+)?Z)(\s)/;
  function shortStamp(t) {
    const m = reStamp.exec(t);
    if (!m) return t;
    const d = new Date(m[1].replace(/\.(\d{3})\d*Z$/, '.$1Z'));
    return isNaN(d) ? t : d.toLocaleTimeString('en-GB', { hour12: false }) + t.slice(m[1].length);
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
  function footSay(t, ms) {
    L.foot = t;
    if (logBox().__built) footUi();
    clearTimeout(footTimer);
    if (ms) footTimer = setTimeout(() => { L.foot = ''; if (logBox().__built) footUi(); }, ms);
  }
  function copyLines() {
    const text = L.rows.map((i) => L.lines[i]).join('\r\n');
    send('copy', { text: text });
    footSay('Copied ' + plural(L.rows.length, 'line', 'lines') + '.', 4000);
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
      if ((e.ctrlKey || e.metaKey) && (e.key === 'f' || e.key === 'F')) { e.preventDefault(); const q = $('[data-in="search"]', box); q.focus(); q.select(); return true; }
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
  function say(t) { sayEl.textContent = ''; setTimeout(() => { sayEl.textContent = t; }, 60); }

  // ================================================================ the dialog, confirmations, the export

  const modal = $('#modal');
  let dlg = null, dlgFocus = null, dlgKey = null;
  // o: {title, lead, body (HTML), yes, no, danger, onYes, onNo, onOpen(bodyEl), wait (a spinner, no buttons)}
  function dialog(o) {
    if (modal.hidden) { dlgFocus = document.activeElement; dlgKey = dlgFocus && (dlgFocus.getAttribute('data-key') || dlgFocus.getAttribute('data-act')); }
    $('#dlg-h').innerHTML = (o.wait ? icon('spin', 'spin') : '') + esc(o.title);
    $('#dlg-lead').textContent = o.lead || '';
    $('#dlg-body').onchange = null;
    $('#dlg-body').innerHTML = o.body || '';
    $('.dialog', modal).classList.toggle('is-wide', !!o.wide);          // (room for a release's notes)
    const yes = $('#dlg-yes'), no = $('#dlg-no');
    yes.textContent = o.yes || '';
    yes.hidden = !o.yes;
    yes.disabled = false;                     // (the import's list turns it off while no save is on)
    yes.className = 'btn ' + (o.danger ? 'danger-fill' : 'light');
    no.textContent = o.no || '';
    no.hidden = !o.no;
    $('.dlg-foot', modal).hidden = !o.yes && !o.no;
    dlg = o;
    modal.hidden = false;
    app.inert = true;
    if (o.onOpen) o.onOpen($('#dlg-body'));
    const sheet = $('.dialog', modal);
    sheet.scrollTop = 0;
    // Long reports open at the heading. Don't scroll to a footer outside the viewport.
    (sheet.scrollHeight > sheet.clientHeight ? sheet : o.no ? no : o.yes ? yes : sheet).focus({ preventScroll: true });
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
  // a click on the dimmed page around the dialog is its No (not while it waits on the host, and not a drag that began
  // inside it, such as selecting the details' text)
  let downOnBackdrop = false;
  modal.addEventListener('pointerdown', (e) => { downOnBackdrop = e.target === modal; });
  modal.addEventListener('click', (e) => {
    const ok = downOnBackdrop && e.target === modal && dlg && !dlg.wait;
    downOnBackdrop = false;
    if (ok) closeDialog(false);
  });

  // the steps that need a yes first
  function confirmStep(cmd) {
    if (cmd === 'stopGame') dialog({
      title: 'Stop the game?', lead: 'It closes at once. Anything since your last save is lost.',
      yes: 'Stop the game', no: 'Keep playing', danger: true, onYes: () => send('stopGame'),
    });
    // (the host clears a cache only with confirmed: true, sent from these yeses and from nowhere else)
    else if (cmd === 'clearPipelines') dialog({
      title: 'Clear the pipelines?', lead: 'The compiled pipelines are deleted. The next start compiles them again, about 15 minutes on the tested PC.',
      yes: 'Clear', no: 'Cancel', danger: true, onYes: () => send('clearPipelines', { confirmed: true }),
    });
    else if (cmd === 'clearDstorage') dialog({
      title: 'Clear the stream cache?', lead: 'What the game streamed and larp decoded is deleted. Nothing is compiled again: the game decodes what it streams again as you play, ' +
        'and the cache fills up again.',
      yes: 'Clear', no: 'Cancel', danger: true, onYes: () => send('clearDstorage', { confirmed: true }),
    });
    else if (cmd === 'clearShaders') dialog({
      title: 'Clear the shaders?', lead: 'The translated shaders are deleted. The next start translates them again and takes longer, up to about 15 minutes on the tested PC.',
      yes: 'Clear', no: 'Cancel', danger: true, onYes: () => send('clearShaders', { confirmed: true }),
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
      lead: 'One .zip for a bug report: this session’s log, larp’s crash and stall reports when there are any, the settings and ' +
        'a summary of this PC. Nothing is sent anywhere.',
      body: '<label class="opt two"><button class="tog sm" type="button" role="switch" data-act="tog" data-key="exp-hide" id="exp-hide" aria-checked="' + exportHide + '"><i></i></button>' +
        '<span><b>Hide my user name and folders</b><small>They become &lt;user&gt;, &lt;pc&gt; and &lt;folder&gt;. The game’s own folder stays as it is.</small></span></label>',
      yes: 'Choose where to save', no: 'Cancel',
      onYes: () => { const t = $('#exp-hide'); exportHide = !t || t.getAttribute('aria-checked') === 'true'; send('export', { id: exportId, hide: exportHide }); },
    });
  }
  // the host's save dialog said yes: the .zip is being written
  function exporting() { dialog({ title: 'Saving the log…', wait: true }); }
  function exported(m) {
    if (m.cancelled) { if (dlg && dlg.wait) closeDialog(false); return; }
    if (m.ok) dialog({
      title: 'Log saved', lead: (m.name || 'The .zip') + (m.bytes ? ', ' + sizeText(m.bytes) : '') + '.',
      body: (m.folder ? '<p class="dlg-path">' + pathHTML(m.folder) + '</p>' : '') +
        '<p class="dlg-note">' + (m.hidden ? 'Your user name and folders were replaced.' : 'Nothing was hidden.') + '</p>' +
        (exportId && exportId !== LAUNCHER_LOG ? '<button class="btn sm quiet dlg-link" type="button" data-act="copySummary" data-key="exp-summary" data-id="' + esc(exportId) +
          '" title="A few lines on this session for the chat or a bug report, your names and folders taken out">' + icon('copy') + '<span>Copy summary</span></button>' : ''),
      onOpen: (b) => requestAnimationFrame(() => fitPaths(b)),
      yes: 'Show in folder', no: 'Done', onYes: () => send('open', { what: 'export' }),
    });
    else problem({
      // (.NET's "Access to the path '…' is denied." said plainly; the error as it came in the details)
      title: 'The log wasn’t saved', lead: (/^Access to the path/i.test(m.error || '') ? 'Windows didn’t allow saving there.' : 'Something went wrong while saving it.') +
        ' Pick another folder and try again.',
      details: m.error ? 'LARPSLOP ' + ((S && S.version) || '') + ', exporting a log\nError: ' + m.error : '',
      yes: 'Try again', onYes: () => { if (exportId) send('export', { id: exportId, hide: exportHide }); },
    });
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
    say(m.ok ? 'Summary copied' : 'The summary wasn’t copied');
    if (openId === 'log') footSay(m.ok ? 'Summary copied (' + m.chars + ' characters). Paste it in the chat or a bug report.' : 'The summary wasn’t copied: ' + (m.error || 'an error'), 5000);
    if (!el) return;
    const was = el.innerHTML;
    el.innerHTML = icon(m.ok ? 'check' : 'x') + '<span>' + (m.ok ? 'Copied' : 'Not copied') + '</span>';
    if (!m.ok && m.error) el.title = m.error;
    clearTimeout(el.__t);
    el.__t = setTimeout(() => { if (el.isConnected) el.innerHTML = was; }, 2500);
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
    const safe = () => step('Try one run without extra switches or troubleshooting overrides.', ['playSafe', 'Safe launch']);
    const report = () => { if (x.id) step('If the crash happens again, include the log or summary in your report.'); };
    switch (id) {
      case 'vcrt':
        step('Install the Microsoft Visual C++ Redistributable (x64), then play again.', ['vcredist', 'Get the runtime']);
        break;
      case 'cpu':
        step('This processor lacks instructions the game was built for (AVX2 and others). There is no setting that changes this: it needs a newer processor.');
        break;
      case 'os':
        step('Update Windows (Settings, Windows Update), and install the latest Visual C++ Redistributable (x64).', ['vcredist', 'Get the runtime']);
        break;
      case 'commit':
        step('Check that Windows manages virtual memory automatically and the drive has free space.');
        step('Close other large programs (browsers, other games) before playing.');
        break;
      case 'version':
        step('LARPSLOP runs one version of the game. Choose the folder of that version in Settings, Game, or check the README for the version it needs.', ['settingsGame', 'Game settings']);
        break;
      case 'files':
        step('larp.exe couldn’t read its shader-replace folder. Unpack the whole LARPSLOP zip again into a new folder, then copy your settings over or set them again.');
        break;
      case 'oldgpu': case 'nodevice': case 'nomesh':
        step('Install the newest graphics driver from your card maker’s site (AMD, NVIDIA or Intel), then play again.');
        if (id === 'nodevice') step('Check that the D3D12 folder is beside larp.exe: unpack the whole zip again if it isn’t.');
        if (id === 'nomesh') step('The game needs mesh shaders (shader model 6.6). Older cards can’t draw it whatever the settings.');
        break;
      case 'gpu-removed': case 'driver':
        step(id === 'driver' ? 'Update the graphics driver from your card maker’s site, then play again.'
          : 'The card stopped answering. Update the graphics driver, and undo any overclock or undervolt for a test.');
        if (over) step('Card memory exceeded its budget. Try lower texture detail or resolution.', ['displaySettings', 'Display settings']);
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
        if (x.how === 'failed') {
          if (x.id) step('Check the last lines of the log for startup errors.', ['openLog', 'Open log']);
          step('Look for failed checks on this PC.', ['pcCheck', 'PC check']);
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
    const run = x.run || {};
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
    const w = troubleWords(x), steps = crashSteps(x), playing = !!(S && S.busy);
    const btn = (a) => {
      const off = playing && /^(playSafe|playDred)$/.test(a[0]);
      return '<button class="btn sm" type="button" data-act="crashDo" data-do="' + a[0] + '" data-id="' + esc(x.id) + '" data-key="crash-' + a[0] + '"' +
        (off ? ' aria-disabled="true" title="The game is running."' : '') + '>' + esc(a[1]) + '</button>';
    };
    const list = steps.length ? '<h4 class="sgrp">What to try</h4><ol class="crash-steps">' +
      steps.map((p) => '<li><span>' + esc(p.t) + '</span>' + (p.act ? btn(p.act) : '') + '</li>').join('') + '</ol>' : '';
    const tools = x.id && x.id !== LAUNCHER_LOG ? '<div class="crash-tools">' +
      '<button class="btn sm quiet" type="button" data-act="copySummary" data-key="crash-summary" data-id="' + esc(x.id) + '" title="A few lines on this session for the chat or a bug report, your names and folders taken out">' +
        icon('copy') + '<span>Copy summary</span></button>' +
      '<button class="btn sm quiet" type="button" data-act="crashDo" data-do="openLog" data-id="' + esc(x.id) + '" data-key="crash-openLog">' + icon('log') + '<span>Open log</span></button>' +
      '<button class="btn sm quiet" type="button" data-act="crashDo" data-do="export" data-id="' + esc(x.id) + '" data-key="crash-export">' + icon('down') + '<span>Export log</span></button>' +
      '</div>' : '';
    dialog({
      title: x.how === 'failed' ? 'The game didn’t start' : 'The game stopped',
      lead: w.say + (w.det.length ? ' ' + w.det.join(', ') + '.' : ''),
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
    else if (what === 'playDred') playDred();
    else if (what === 'vcredist') send('open', { what: 'vcredist' });
    else if (what === 'displaySettings') openDrawer('settings', { cat: 'display' });
    else if (what === 'settingsGame') openDrawer('settings', { cat: 'game' });
    else if (what === 'pcCheck') openDrawer('pc');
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
  // What to choose (a folder, or a .zip), the host's picker, "Looking for saves…", what was found (each save on or off,
  // and what of the player's it replaces), "Importing…", then what came of it. The host only imports saves its own
  // look found, by name, and moves any save of the player's it replaces to a backups folder first.

  const SAVES_AT = '<span class="mono nw">data\\7952987A\\saves</span>';
  let importToken = null;
  function importStart() {
    dialog({
      title: 'Import saves',
      lead: 'Choose the folder your saves are in, or a .zip of them. You’ll see what’s in it before anything is copied.',
      body: '<p class="dlg-note">From another build of larp: its ' + SAVES_AT + ' folder, or any folder above it. A .rar or .7z: unpack it first.</p>' +
        '<button class="btn sm quiet dlg-link" type="button" data-act="importZip" data-key="import-zip">' + icon('pkg') + 'Choose a .zip instead</button>',
      yes: 'Choose a folder', no: 'Cancel',
      onYes: () => send('importSaves', { from: 'folder' }),
    });
  }
  const importLabel = (k) => (k === 1 ? 'Import 1 save' : 'Import ' + k + ' saves');
  const closeFirst = { title: 'Close the game first', lead: 'Saves can’t be imported while the game runs: it reads and writes them.' };

  // the host's look: begun, cancelled, or what it found
  function saveScan(m) {
    if (m.cancelled) { if (dlg && dlg.wait) closeDialog(false); return; }
    if (m.state === 'looking') { dialog({ title: m.zip ? 'Opening the .zip…' : 'Looking for saves…', wait: true }); return; }
    if (m.kind === 'busy') { problem(closeFirst); return; }
    if (m.kind === 'gone') { problem({ title: 'That backup is gone', lead: 'Its folder isn’t in the backups any more. Nothing was changed.' }); return; }
    if (m.kind === 'error') {
      problem({ title: m.zip ? 'The .zip couldn’t be opened' : 'The folder couldn’t be looked through', lead: m.words + ' Nothing was changed.',
                details: m.details, yes: 'Choose again', onYes: importStart });
      return;
    }
    if (m.kind === 'own') {
      dialog({ title: 'These are LARPSLOP’s own saves', lead: 'The only saves in that folder are the ones LARPSLOP already keeps. Choose the folder of the saves you want to bring in: another build’s, or a download.',
               yes: 'Choose again', no: 'Close', onYes: importStart });
      return;
    }
    if (!m.ok) { noneFound(m); return; }
    chooseSaves(m);
  }

  function noneFound(m) {
    const broken = m.broken || [];
    const details = ['LARPSLOP ' + ((S && S.version) || '') + ', importing saves', 'Looked in: ' + m.from,
      'Folders looked through: ' + n(m.looked) + (m.cut ? ' (stopped at the limit)' : ''), 'Saves found: none']
      .concat(broken.map((b) => 'Not whole: ' + b)).join('\n');
    problem({
      title: 'No saves found there',
      lead: broken.length ? 'Something in there looks like a save, but it isn’t whole, so it can’t be imported. The details say what’s missing.'
                          : 'Nothing in that ' + (m.zip ? '.zip' : 'folder') + ' is a save.',
      body: '<p class="dlg-note">A save is a folder like <span class="mono nw">SARC0001~f3a9b5e1a0576e49</span> with a <span class="mono">v1</span> folder in it (or v2, v3…) ' +
        'that holds a file named <span class="mono">manifest</span> and files named 0, 1… Another build keeps them in its ' + SAVES_AT + ' folder.</p>',
      details: details, yes: 'Choose again', onYes: importStart,
    });
  }

  // one save found: on or off, its names, time and size, what it replaces (warned when the player's is newer), and
  // whether it's encrypted
  function saveRow(v, i) {
    const name = v.display || v.name;
    const bits = [v.name !== name ? esc(v.name) : '', esc(whenText(v.when)), esc(sizeText(v.bytes))].filter(Boolean).join(SEP);
    let what = '<small class="sv-new">New here</small>';
    if (v.replaces) {
      const newer = !!v.yoursWhen && Date.parse(v.yoursWhen) > Date.parse(v.when);
      const yours = v.yours && v.yours !== name ? ' “' + esc(v.yours) + '”' : '';
      what = '<small class="' + (newer ? 'sv-warn' : 'sv-rep') + '">' + (newer ? icon('bang') : '') + '<span>Replaces yours' + yours +
        (v.yoursWhen ? (newer ? ', which is newer (' + esc(whenText(v.yoursWhen)) + ')' : ' from ' + esc(whenText(v.yoursWhen))) : '') + '</span></small>';
    }
    const enc = v.encrypted ? '<small class="sv-warn">' + icon('lock') + '<span>Encrypted by another build, so it may not load here</span></small>' : '';
    return '<li><button class="tog sm" type="button" role="switch" aria-checked="true" data-act="svPick" data-name="' + esc(v.name) + '" id="sv-' + i +
      '" aria-label="Import ' + esc(name) + '"><i></i></button><label class="sv-t" for="sv-' + i + '"><b>' + esc(name) + '</b><small>' + bits + '</small>' + what + enc + '</label></li>';
  }

  function chooseSaves(m) {
    importToken = m.token;
    const saves = m.saves || [], broken = m.broken || [];
    let body = '<p class="dlg-path">' + pathHTML(m.from) + '</p><ul class="svl">' + saves.map(saveRow).join('') + '</ul>';
    if (saves.some((v) => v.replaces)) body += '<p class="dlg-note">Saves of yours it replaces are moved to a backups folder first, not deleted.</p>';
    if (saves.some((v) => v.encrypted)) body += '<p class="dlg-warn">' + icon('lock') + '<span>An encrypted save was made by a build that encrypts saves, such as regular larp. ' +
      'LARPSLOP’s game reads unencrypted saves, so it may not load. If it doesn’t, the save of yours it replaced is in the backups.</span></p>';
    const left = [];
    if (m.older) left.push(plural(m.older, 'older copy', 'older copies') + ' of the same saves');
    if (broken.length) left.push(plural(broken.length, 'folder', 'folders') + ' that ' + (broken.length === 1 ? 'isn’t a whole save' : 'aren’t whole saves') +
      ' (' + esc(broken.slice(0, 2).join('; ')) + (broken.length > 2 ? '; …' : '') + ')');
    if (left.length) body += '<p class="dlg-note">Left out: ' + left.join(', and ') + '.</p>';
    dialog({
      title: saves.length === 1 ? 'Import this save?' : 'Import these saves?',
      lead: saves.length === 1 ? '1 save found' + (m.zip ? ' in the .zip' : '') + '.' : saves.length + ' saves found' + (m.zip ? ' in the .zip' : '') + '. Turn off any you don’t want.',
      body: body, yes: importLabel(saves.length), no: 'Cancel',
      onOpen: (b) => requestAnimationFrame(() => fitPaths(b)),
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
    if (m.state === 'importing') { dialog({ title: m.count === 1 ? 'Importing the save…' : 'Importing ' + m.count + ' saves…', wait: true }); return; }
    if (m.kind === 'busy') { problem(closeFirst); return; }
    const backups = '<button class="btn sm quiet dlg-link" type="button" data-act="open" data-what="backups" data-key="open-backups">' + icon('out') + 'Show the backups</button>';
    if (m.ok) {
      dialog({
        title: m.count === 1 ? 'Save imported' : m.count + ' saves imported',
        lead: (m.count === 1 ? 'It’s' : 'They’re') + ' in LARPSLOP’s saves now. Start the game and load from its menu.',
        body: m.replaced ? '<p class="dlg-note">' + (m.replaced === 1 ? 'The save of yours it replaced is' : 'The ' + m.replaced + ' saves of yours it replaced are') +
          ' in the backups folder:</p><p class="dlg-path">' + pathHTML(m.backup || '') + '</p>' + backups : '',
        onOpen: (b) => requestAnimationFrame(() => fitPaths(b)),
        yes: 'Done',
      });
      return;
    }
    problem({
      title: m.undone ? 'The saves weren’t imported' : 'The import stopped part-way',
      lead: m.words + (m.undone ? ' Nothing was changed: your saves are as they were.' : ' Not everything could be put back. Your saves that were being replaced are in the backups folder.'),
      body: m.undone ? '' : backups, details: m.details, yes: m.undone ? 'Try again' : '', onYes: importStart,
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
    if (m.state === 'reading') { dialog({ title: 'Reading your saves…', wait: true }); return; }
    if (!m.ok) { problem({ title: 'Your saves couldn’t be read', lead: (m.words || 'Something went wrong.') + ' Nothing was changed.' }); return; }
    const saves = m.saves || [], backups = m.backups || [];
    const bwhy = S && S.busy && /^(running|starting|compiling)$/.test(S.busy.stage || '') ? 'Close the game first: it writes the saves while it runs.' : '';
    let body = '<h4 class="sgrp">Your saves</h4>' + (saves.length ? '<ul class="svl svm">' + saves.map(managedRow).join('') + '</ul>'
      : '<p class="dlg-note">No saves yet. Play, or bring some in with Import.</p>');
    body += '<h4 class="sgrp">Backups</h4>' + (backups.length
      ? '<p class="dlg-note">Restore lets you choose which saves to bring back. We keep a backup of any saves you replace.</p>' +
        '<ul class="svl svm">' + backups.map(backupRow).join('') + '</ul>'
      : '<p class="dlg-note">None. An import moves the saves it replaces here, so nothing is lost.</p>');
    body += '<button class="btn sm quiet dlg-link" type="button" data-act="open" data-what="backups" data-key="open-backups">' + icon('out') + 'Show the backups folder</button>';
    dialog({
      title: 'Manage saves', lead: saves.length ? plural(saves.length, 'save', 'saves') + ' in LARPSLOP’s saves folder.' : '',
      body: body, wide: true,
      yes: saves.length && !bwhy ? 'Back up to a .zip' : '', no: 'Close',
      onYes: () => send('backupSaves'),
    });
  }
  // the backup .zip: being written, then what came of it
  function saveBackup(m) {
    if (m.cancelled) { if (dlg && dlg.wait) closeDialog(false); return; }
    if (m.state === 'saving') { dialog({ title: 'Backing up your saves…', wait: true }); return; }
    if (m.kind === 'busy') { problem({ title: 'Close the game first', lead: 'Saves can’t be backed up while the game runs: it writes them.' }); return; }
    if (m.ok) {
      say(m.count === 1 ? 'Save backed up' : m.count + ' saves backed up');
      dialog({
        title: m.count === 1 ? 'Save backed up' : m.count + ' saves backed up', lead: (m.name || 'The .zip') + (m.bytes ? ', ' + sizeText(m.bytes) : '') + '.',
        body: (m.folder ? '<p class="dlg-path">' + pathHTML(m.folder) + '</p>' : '') +
          '<p class="dlg-note">To bring them back, here or on another PC: Settings, Game, Saves, Import, then choose this .zip.</p>',
        onOpen: (b) => requestAnimationFrame(() => fitPaths(b)),
        yes: 'Show in folder', no: 'Done', onYes: () => send('open', { what: 'saveZip' }),
      });
      return;
    }
    if (m.kind === 'none') { problem({ title: 'No saves to back up', lead: 'LARPSLOP’s saves folder holds no whole save yet.' }); return; }
    problem({ title: 'The backup wasn’t saved', lead: (m.words || 'Something went wrong.') + ' No .zip was left behind and your saves are as they were.',
              details: m.details, yes: 'Try again', onYes: () => send('backupSaves') });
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
  function playSafe() {
    if (!S || S.firstStart || S.busy || playWhy(S)) return;
    dialog({ title: 'Safe launch', lead: 'Ignore extra switches, troubleshooting options and custom compilation settings for one run. Your picture settings and saves stay in use.',
      yes: 'Play once', no: 'Cancel', onYes: () => {
        if (S.lastSession) endedSeen = S.lastSession.at;
        send('playSafe');
      } });
  }

  // what a data-act does; LarpSlop.act(name, fn) adds one (fn(el, event))
  const ACTS = {
    drawer: (el) => { const id = el.dataset.drawer; if (openId === id) closeDrawer(); else openDrawer(id); },
    close: () => closeDrawer(),
    pickGame: () => { if (S && S.firstStart) pickedHere = true; send('pickGame'); },
    play: play,
    displaySettings: () => openDrawer('settings', { cat: 'display' }),
    playDred: playDred,
    playSafe: playSafe,
    choosePreset: choosePreset,
    profiles: manageProfiles,
    loadProfile: (el) => useProfile(el, 'load'),
    restoreProfile: (el) => useProfile(el, 'restore'),
    replaceProfile: (el) => useProfile(el, 'replace'),
    deleteProfile: (el) => useProfile(el, 'delete'),
    resetCategory: resetCategory,
    lowerTextures: () => control('texture_detail', '1 level down'),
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
      const row = hit.closest('.srow, .krow') || hit;
      row.tabIndex = -1;
      row.focus({ preventScroll: true });
      row.scrollIntoView({ block: 'center' });
    },
    pickCache: () => send('pickCache'),
    seriesS: () => setting('console', 'series-s'),
    defaultCache: () => send('defaultCache'),
    shortcut: (el) => {
      const make = el.getAttribute('aria-checked') !== 'true';
      el.setAttribute('aria-checked', String(make));
      const st = el.previousElementSibling;
      if (st && st.classList.contains('state')) st.textContent = make ? 'On' : 'Off';
      send('shortcut', { make: make });
    },
    open: (el) => send('open', { what: el.dataset.what }),
    clearPipelines: () => confirmStep('clearPipelines'),
    clearShaders: () => confirmStep('clearShaders'),
    clearDstorage: () => confirmStep('clearDstorage'),
    // the caches: measured again; moved (the host's folder picker and check first, then its confirm: cacheMove)
    cacheSizes: () => send('sizes'),
    moveCaches: () => send('moveCaches'),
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
    updNotesPage: () => send('open', { what: 'notes' }),
    // the Log
    logPick: (el) => pick(el.dataset.id, false),
    logCopy: () => copyLines(),
    follow: () => setFollow(!L.follow),
    jump: () => { setFollow(true); $('.lview', logBox()).focus(); },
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
      send('copy', { text: t.textContent.replace(/\r?\n/g, '\r\n') });
      el.innerHTML = icon('check') + '<span>Copied</span>';
      clearTimeout(el.__t);
      el.__t = setTimeout(() => { el.innerHTML = icon('copy') + '<span>Copy details</span>'; }, 2000);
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
    if (g.dataset.set) setting(g.dataset.set, b.dataset.value);
    if (g.dataset.seg && SEGS[g.dataset.seg]) SEGS[g.dataset.seg](b.dataset.value);
  }

  document.addEventListener('input', (e) => { const k = e.target.dataset && e.target.dataset.in; if (k && INPUTS[k]) INPUTS[k](e.target, e); });
  document.addEventListener('focusout', (e) => { const k = e.target.dataset && e.target.dataset.in; if (k && BLURS[k]) BLURS[k](e.target, e); });

  document.addEventListener('keydown', (e) => {
    if (!modal.hidden) {
      if (e.key === 'Escape') { e.preventDefault(); if (!dlg || !dlg.wait) closeDialog(false); }
      else if (e.key === 'Tab') trap(e, $('.dialog', modal));
      return;
    }
    // Ctrl+, Settings, Ctrl+L the log, Ctrl+I the PC check (pressed again: closed); not while typing or a key is being
    // changed, nor before the first start's setup
    if (e.ctrlKey && !e.altKey && !e.shiftKey && !e.metaKey && !capture && S && !S.firstStart && !(e.target.closest && e.target.closest('input, textarea'))) {
      const to = e.key === ',' ? 'settings' : e.key === 'l' || e.key === 'L' ? 'log' : e.key === 'i' || e.key === 'I' ? 'pc' : '';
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

  // Tab and Shift+Tab stay inside a drawer or the dialog
  function trap(e, box) {
    const f = $$('button, summary, [href], input, textarea, select, [tabindex]:not([tabindex="-1"])', box)
      .filter((x) => !x.disabled && !x.hidden && x.offsetParent !== null);
    if (!f.length) return;
    const i = f.indexOf(document.activeElement);
    if (e.shiftKey && i <= 0) { e.preventDefault(); f[f.length - 1].focus(); }
    else if (!e.shiftKey && (i === f.length - 1 || i < 0)) { e.preventDefault(); f[0].focus(); }
  }

  // No browser behaviour inside the launcher: no context menu, no file dropped onto the window.
  document.addEventListener('contextmenu', (e) => { if (!e.target.closest('textarea, input')) e.preventDefault(); });
  document.addEventListener('dragover', (e) => e.preventDefault());
  document.addEventListener('drop', (e) => e.preventDefault());

  // ================================================================ the scene: a night skyline over water, painted

  function rng(seed) {
    let a = seed >>> 0;
    return function () {
      a = (a + 0x6d2b79f5) >>> 0;
      let t = Math.imul(a ^ (a >>> 15), 1 | a);
      t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
      return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
    };
  }
  const PAL = { sodium: [255, 196, 138], warm: [255, 226, 196], amber: [255, 158, 84], pink: [255, 84, 166], magenta: [206, 92, 255], white: [255, 244, 232], ice: [196, 228, 255] };
  const pickColour = (R, table) => { let x = R() * table.reduce((s, t) => s + t[1], 0); for (const t of table) { if ((x -= t[1]) <= 0) return PAL[t[0]]; } return PAL[table[0][0]]; };
  const rgba = (c, a) => 'rgba(' + c[0] + ',' + c[1] + ',' + c[2] + ',' + a + ')';
  function glow(ctx, x, y, rx, ry, stops) {
    ctx.save();
    ctx.translate(x, y);
    ctx.scale(1, ry / rx);
    const g = ctx.createRadialGradient(0, 0, 0, 0, 0, rx);
    stops.forEach((s) => g.addColorStop(s[0], s[1]));
    ctx.fillStyle = g;
    ctx.beginPath(); ctx.arc(0, 0, rx, 0, Math.PI * 2); ctx.fill();
    ctx.restore();
  }
  function setup(canvas, w, h, dpr) {
    canvas.width = Math.round(w * dpr);
    canvas.height = Math.round(h * dpr);
    const ctx = canvas.getContext('2d');
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    return ctx;
  }

  // Nine towers on a 1280 x 800 grid (x from the left, h up from the water line), none left of 46 % of the width, so the
  // wordmark's corner stays water and sky.
  const TOWERS = [
    { x: 592, w: 58, h: 92, kind: 'flat' }, { x: 640, w: 76, h: 168, kind: 'step' }, { x: 718, w: 50, h: 124, kind: 'slant' },
    { x: 760, w: 98, h: 212, kind: 'tiers' }, { x: 850, w: 62, h: 290, kind: 'spire' }, { x: 906, w: 88, h: 222, kind: 'crown' },
    { x: 990, w: 56, h: 306, kind: 'antenna' }, { x: 1042, w: 96, h: 172, kind: 'flat' }, { x: 1132, w: 158, h: 238, kind: 'step' },
  ];
  const FILL = ['#140c22', '#110a1f', '#170e27', '#0f0a1c', '#0d0918', '#130b21', '#0e091a', '#180e28', '#100a1d'];

  function paintFar(canvas, w, h, dpr) {
    const ctx = setup(canvas, w, h, dpr);
    const R = rng(1987);
    const sx = w / 1280, sy = h / 800;
    const hz = Math.round(h * 0.6);
    const cx = w * 0.72;

    // the sky: a deliberate run from deep blue at the top through violet to a warm horizon (no murk up top)
    let g = ctx.createLinearGradient(0, 0, 0, hz);
    g.addColorStop(0, '#0b0f2e'); g.addColorStop(0.32, '#171442'); g.addColorStop(0.62, '#33185a'); g.addColorStop(0.86, '#5a1f5e'); g.addColorStop(1, '#7a2a62');
    ctx.fillStyle = g; ctx.fillRect(0, 0, w, hz);
    g = ctx.createLinearGradient(0, hz, 0, h);
    g.addColorStop(0, '#2c1238'); g.addColorStop(0.22, '#140b22'); g.addColorStop(1, '#040409');
    ctx.fillStyle = g; ctx.fillRect(0, hz, w, h - hz);
    // a cool breath high on the right
    glow(ctx, w * 0.9, h * 0.06, w * 0.46, h * 0.32, [[0, 'rgba(80,110,240,.16)'], [1, 'rgba(0,0,0,0)']]);

    // the city's own light in the haze behind it and the horizon glow, kept right of the wordmark's column
    const G = document.createElement('canvas');
    const gc = setup(G, w, h, dpr);
    glow(gc, cx, hz, w * 0.44, h * 0.5, [[0, 'rgba(170,60,130,.42)'], [0.45, 'rgba(110,40,112,.2)'], [1, 'rgba(0,0,0,0)']]);
    glow(gc, cx, hz, w * 0.5, h * 0.2, [[0, 'rgba(255,160,118,.55)'], [0.3, 'rgba(240,84,132,.26)'], [0.7, 'rgba(110,40,120,.08)'], [1, 'rgba(0,0,0,0)']]);
    gc.globalCompositeOperation = 'destination-in';
    let fade = gc.createLinearGradient(w * 0.36, 0, w * 0.52, 0);
    fade.addColorStop(0, 'rgba(0,0,0,0)'); fade.addColorStop(1, 'rgba(0,0,0,1)');
    gc.fillStyle = fade; gc.fillRect(0, 0, w, h);
    ctx.drawImage(G, 0, 0, w, h);

    const L = document.createElement('canvas');            // every light, bloomed later
    const lc = setup(L, w, h, dpr);
    lc.globalCompositeOperation = 'lighter';
    const M = document.createElement('canvas');            // the tower masses, for the soft edge and the reflection
    const mc = setup(M, w, h, dpr);

    // far row: low hazy blocks, lighter than the towers (distance), a very few windows
    ctx.save();
    ctx.filter = 'blur(' + 2.5 * sx + 'px)';
    ctx.fillStyle = '#2e1438';
    for (let x = w * 0.46; x < w;) {
      const bw = (18 + R() * 40) * sx;
      const near = Math.min(1, Math.max(0, (x - w * 0.46) / (w * 0.12)));
      const bh = (14 + Math.pow(R(), 1.4) * 80) * sy * (0.35 + 0.65 * near);
      ctx.fillRect(x, hz - bh, bw, bh + 2);
      for (let k = 0, m = Math.round((bw * bh) / 700); k < m; k++) {
        lc.fillStyle = rgba(pickColour(R, [['sodium', 3], ['warm', 2]]), 0.12 + R() * 0.12);
        lc.fillRect(x + 3 + R() * (bw - 6), hz - 5 - R() * (bh - 8), 1.6 * sx, 2.2 * sy);
      }
      x += bw * (0.6 + R() * 0.5);
    }
    ctx.restore();

    // the nine towers: solid masses, lit floors in rows, a little rooftop furniture
    const tints = [
      [['sodium', 5], ['warm', 4], ['white', 1]], [['warm', 5], ['white', 3], ['sodium', 2]],
      [['ice', 4], ['white', 3], ['warm', 1]], [['amber', 3], ['sodium', 4], ['warm', 2]],
    ];
    let beacon = null;
    const rims = [], roofs = [];
    TOWERS.forEach((T, i) => {
      const x = T.x * sx, tw = T.w * sx, th = T.h * sy;
      const top = hz - th;
      const tiers = [];
      const tier = (fx0, fw, f0, f1) => tiers.push({ x: x + tw * fx0, w: tw * fw, y0: hz - th * f0, y1: hz - th * f1 });
      if (T.kind === 'step') { tier(0, 1, 0, 0.8); tier(0.16, 0.68, 0.8, 1); }
      else if (T.kind === 'tiers') { tier(0, 1, 0, 0.62); tier(0.12, 0.76, 0.62, 0.84); tier(0.28, 0.44, 0.84, 1); }
      else if (T.kind === 'spire') { tier(0, 1, 0, 0.9); tier(0.22, 0.56, 0.9, 1); }
      else if (T.kind === 'slant') { tier(0, 1, 0, 0.86); }
      else { tier(0, 1, 0, 1); }

      mc.fillStyle = FILL[i % FILL.length];
      tiers.forEach((t) => { mc.fillRect(t.x, t.y1, t.w, t.y0 - t.y1 + 3); roofs.push(t); });
      mc.beginPath();
      if (T.kind === 'slant') { mc.moveTo(x, hz - th * 0.86); mc.lineTo(x, top); mc.lineTo(x + tw, hz - th * 0.86 + 0.5); mc.closePath(); }
      if (T.kind === 'crown') {
        // a stepped crown, flat on top (a gable read as a house)
        const s1 = { x: x + tw * 0.14, w: tw * 0.72, y1: top - 12 * sy }, s2 = { x: x + tw * 0.32, w: tw * 0.36, y1: top - 23 * sy };
        mc.rect(s1.x, s1.y1, s1.w, top - s1.y1 + 1); mc.rect(s2.x, s2.y1, s2.w, s1.y1 - s2.y1 + 1);
        roofs.push(s1, s2);
      }
      mc.fill();
      if (T.kind === 'spire') {
        const mx = x + tw / 2;
        mc.fillRect(mx - 1.6 * sx, top - 48 * sy, 3.2 * sx, 50 * sy);
        beacon = { x: mx, y: top - 50 * sy };
      }
      if (T.kind === 'antenna') {
        const ax = x + tw * 0.68;
        mc.fillRect(ax - 1, top - 36 * sy, 2, 38 * sy);
        lc.fillStyle = 'rgba(255,72,72,.95)'; lc.beginPath(); lc.arc(ax, top - 37 * sy, 2.2, 0, Math.PI * 2); lc.fill();
      }
      if (T.kind === 'crown') { lc.fillStyle = rgba(PAL.pink, 0.8); lc.fillRect(x + 4 * sx, top + 7 * sy, tw - 8 * sx, 2 * sy); }

      // windows: whole floors lit or dark, the same columns all the way up, so each tower reads as a building
      const tint = tints[i % tints.length];
      const p = 0.2 + R() * 0.22;
      const colStep = 5.5 * sx, rowStep = 8 * sy, ww = 2.4 * sx, wh = 3.4 * sy;
      tiers.forEach((t) => {
        const inner = t.w - 9 * sx;
        const cols = Math.max(1, Math.floor(inner / colStep));
        const off = t.x + (t.w - (cols - 1) * colStep - ww) / 2;
        for (let y = t.y1 + 7 * sy; y < t.y0 - 9 * sy; y += rowStep) {
          const f = R();
          const fm = f < 0.22 ? 0 : f < 0.32 ? 2.2 : 1;
          if (!fm) continue;
          let on = R() < p * fm;
          let col = pickColour(R, tint);
          for (let c = 0; c < cols; c++) {
            if (R() < 0.16) { on = R() < p * fm; if (R() < 0.25) col = pickColour(R, tint); }
            if (!on) continue;
            lc.fillStyle = rgba(col, 0.4 + R() * 0.22);
            lc.fillRect(off + c * colStep, y, ww, wh);
          }
        }
      });
      // a rim on the side that faces the glow
      const facesRight = x + tw / 2 < cx;
      tiers.forEach((t) => rims.push({ x: facesRight ? t.x + t.w - 1.2 : t.x, y0: t.y1, y1: t.y0 }));
    });

    // the masses with a soft 2 px edge, a thin roof line and a rim so the silhouettes hold against the glow
    ctx.save(); ctx.filter = 'blur(' + 1.6 * sx + 'px)'; ctx.drawImage(M, 0, 0, w, h); ctx.restore();
    ctx.save();
    ctx.filter = 'blur(0.6px)';
    roofs.forEach((t) => { ctx.fillStyle = 'rgba(255,170,200,.16)'; ctx.fillRect(t.x + 1, t.y1, t.w - 2, 1); });
    rims.forEach((r) => {
      const gr = ctx.createLinearGradient(0, r.y0, 0, r.y0 + (r.y1 - r.y0) * 0.7);
      gr.addColorStop(0, 'rgba(255,150,176,.24)'); gr.addColorStop(1, 'rgba(255,150,176,0)');
      ctx.fillStyle = gr; ctx.fillRect(r.x, r.y0, 1.2, (r.y1 - r.y0) * 0.7);
    });
    ctx.restore();

    // a soft line of road lights under the city
    for (let x = w * 0.47; x < w; x += (10 + R() * 14) * sx) {
      lc.fillStyle = rgba(PAL.sodium, 0.22 + R() * 0.24);
      lc.beginPath(); lc.arc(x, hz - 1.5, 1 + R() * 0.8, 0, Math.PI * 2); lc.fill();
    }
    lc.fillStyle = 'rgba(255,248,240,1)'; lc.beginPath(); lc.arc(beacon.x, beacon.y, 2.4, 0, Math.PI * 2); lc.fill();

    // bloom: the lights a little out of focus, never a sparkle
    ctx.save();
    ctx.globalCompositeOperation = 'lighter';
    ctx.filter = 'blur(18px)'; ctx.globalAlpha = 0.45; ctx.drawImage(L, 0, 0, w, h);
    ctx.filter = 'blur(5px)'; ctx.globalAlpha = 0.4; ctx.drawImage(L, 0, 0, w, h);
    ctx.filter = 'blur(1.2px)'; ctx.globalAlpha = 0.95; ctx.drawImage(L, 0, 0, w, h);
    ctx.restore();
    // mist where the towers meet the water
    glow(ctx, w * 0.78, hz, w * 0.3, 80 * sy, [[0, 'rgba(176,72,132,.34)'], [0.55, 'rgba(132,48,112,.16)'], [1, 'rgba(0,0,0,0)']]);
    glow(ctx, beacon.x, beacon.y, 14 * sx, 14 * sx, [[0, 'rgba(255,236,226,.5)'], [0.35, 'rgba(255,170,200,.14)'], [1, 'rgba(0,0,0,0)']]);

    // reflection: the masses darken the lit water, the lights fall in long soft streaks
    ctx.save();
    ctx.beginPath(); ctx.rect(w * 0.4, hz, w * 0.6, h - hz); ctx.clip();
    ctx.save();
    ctx.translate(0, hz); ctx.scale(1, -1.05); ctx.translate(0, -hz);
    ctx.filter = 'blur(6px)'; ctx.globalAlpha = 0.6; ctx.drawImage(M, 0, 0, w, h);
    ctx.restore();
    ctx.globalCompositeOperation = 'lighter';
    for (let k = 0; k < 8; k++) {
      ctx.save();
      ctx.translate(0, hz + k * 5 * sy); ctx.scale(1, -1.2); ctx.translate(0, -hz);
      ctx.filter = 'blur(2.4px)'; ctx.globalAlpha = 0.22 - k * 0.022; ctx.drawImage(L, 0, 0, w, h);
      ctx.restore();
    }
    ctx.save();
    ctx.translate(0, hz); ctx.scale(1, -1.4); ctx.translate(0, -hz);
    ctx.filter = 'blur(12px)'; ctx.globalAlpha = 0.5; ctx.drawImage(L, 0, 0, w, h);
    ctx.restore();
    ctx.restore();

    // slow water: long soft dark bands, a few warm ripples under the city
    ctx.save();
    ctx.filter = 'blur(1.5px)';
    for (let y = hz + 4; y < h; y += 7 + R() * 9) {
      const depth = (y - hz) / (h - hz);
      ctx.fillStyle = 'rgba(5,4,12,' + (0.22 + R() * 0.22) + ')';
      let x = -40;
      while (x < w) { const len = 120 + R() * 320; if (R() < 0.55) ctx.fillRect(x, y, len, 2 + depth * 4); x += len + 40 + R() * 160; }
    }
    ctx.filter = 'blur(1.2px)';
    for (let i = 0; i < 22; i++) {
      const y = hz + 4 + Math.pow(R(), 1.6) * (h - hz) * 0.45;
      const x = cx + (R() - 0.5) * w * 0.26 * (0.6 + (y - hz) / (h - hz));
      ctx.fillStyle = rgba(R() < 0.7 ? PAL.sodium : PAL.pink, 0.07 + R() * 0.1);
      ctx.fillRect(x, y, 18 + R() * 40, 1.4);
    }
    ctx.restore();

    // the water line, only under the city
    g = ctx.createLinearGradient(w * 0.46, 0, w, 0);
    g.addColorStop(0, 'rgba(255,200,170,0)'); g.addColorStop(0.5, 'rgba(255,200,170,.3)'); g.addColorStop(1, 'rgba(255,200,170,.05)');
    ctx.save(); ctx.filter = 'blur(1px)'; ctx.fillStyle = g; ctx.fillRect(w * 0.46, hz - 0.5, w * 0.54, 1.2); ctx.restore();
  }

  // the lens: two wide, soft washes of light in the right-hand corners (no discs, no specks)
  function paintNear(canvas, w, h, dpr) {
    const ctx = setup(canvas, w, h, dpr);
    ctx.globalCompositeOperation = 'lighter';
    glow(ctx, w * 0.96, h * 0.04, w * 0.3, h * 0.34, [[0, 'rgba(206,92,255,.07)'], [1, 'rgba(0,0,0,0)']]);
    glow(ctx, w * 1.02, h * 0.98, w * 0.3, h * 0.3, [[0, 'rgba(255,158,84,.08)'], [1, 'rgba(0,0,0,0)']]);
  }

  function grainURL() {
    const c = document.createElement('canvas');
    c.width = c.height = 220;
    const ctx = c.getContext('2d');
    const img = ctx.createImageData(220, 220);
    const R = rng(4242);
    for (let i = 0; i < img.data.length; i += 4) {
      const light = R() < 0.5;
      img.data[i] = img.data[i + 1] = img.data[i + 2] = light ? 255 : 0;
      img.data[i + 3] = Math.floor(R() * R() * (light ? 38 : 70));
    }
    ctx.putImageData(img, 0, 0);
    return c.toDataURL('image/png');
  }

  function paintScene() {
    const far = $('.scene .far'), near = $('.scene .near');
    const w = far.clientWidth, h = far.clientHeight;
    if (!w || !h) return;                       // (a window never shown: nothing to paint)
    const dpr = Math.min(window.devicePixelRatio || 1, 2);
    try { paintFar(far, w, h, dpr); paintNear(near, w, h, dpr); } catch (e) { /* the ground colour stays */ }
  }

  // ================================================================ messages

  function render(s) {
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
    }
  }
  let lastTabDone = false;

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
    if (m.type === 'saveScan') saveScan(m);
    if (m.type === 'saveImport') saveImport(m);
    if (m.type === 'savesList') savesList(m);
    if (m.type === 'ask' && m.what === 'stopGame') confirmStep('stopGame');
    if (m.type === 'saveBackup') saveBackup(m);
    if (m.type === 'cacheMove') cacheMove(m);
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
          ' The copy is checked before the old one is deleted. Play waits until the move has finished; anything else in the old folder stays.',
        yes: 'Move', no: 'Cancel',
        onYes: () => send('moveCachesGo', { token: m.token }),
        onNo: () => send('moveCachesCancel', { token: m.token }),
      });
    } else if (m.state === 'refused') dialog({ title: 'Caches not moved', lead: m.words || 'The caches can’t be moved now.', yes: 'OK' });
    else if (m.state === 'failed') dialog({ title: 'Caches not moved', lead: m.words || 'The move failed. The caches are where they were.', yes: 'OK' });
    else if (m.state === 'done') {
      const line = $('#d-settings .saved');
      if (m.note) dialog({ title: 'Caches moved', lead: m.note, yes: 'OK' });
      else if (line) {
        line.innerHTML = icon('check') + esc(m.words || 'Moved');
        line.classList.add('is-on');
        clearTimeout(savedTimer);
        savedTimer = setTimeout(() => line.classList.remove('is-on'), 4000);
      }
    }
  }

  // ---------------------------------------------------------------- start

  $('#mark').innerHTML = MARK;
  $$('[data-icon]').forEach((e) => { e.outerHTML = icon(e.dataset.icon); });
  try { $('.scene .grain').style.backgroundImage = 'url(' + grainURL() + ')'; } catch (e) { /* no grain */ }
  paintScene();
  let resizeTimer = 0;
  window.addEventListener('resize', () => {
    clearTimeout(resizeTimer);
    resizeTimer = setTimeout(() => { paintScene(); fitPaths(document); drawLog(false); pcFade(); }, 120);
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
    // (for the build's self-check) the page's capture of a key: code=name sorted by the code, then the mouse buttons
    keyCodes: () => Object.keys(CODE).sort().map((k) => k + '=' + CODE[k]).join(',') + '|' + MOUSE.join(','),
    ui: { patch: patch, icon: icon, esc: esc, n: n, plural: plural, mins: mins, clockText: clockText, hhmm: hhmm, since: since, gbText: gbText,
          sizeText: sizeText, sep: SEP, judge: judge },
  };
  if (webview) {
    webview.addEventListener('message', (e) => receive(e.data));
    send('ready');
  }
})();
