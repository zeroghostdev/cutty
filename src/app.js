const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;
const dialog = window.__TAURI__.dialog;

const COLORS = ['#FFD23F', '#FF6B4A', '#6ED3A8', '#B9A4FF', '#7CC4FF', '#FF9EC7'];
const $ = (id) => document.getElementById(id);

const S = {
  path: '', name: '', duration: 0, peaks: [],
  start: 0, end: 0,
  cuts: [], titles: [], cover: '', candidates: [], sel: -1,
  parent: '', outdir: '',
  lufs: null, tp: null, loudOn: true,
  hsel: -1, play: null, gapless: false, lengths: [],
};

// ---------------------------------------------------------------- Helfer
function fmt(sec) {
  sec = Math.max(0, Math.round(sec));
  const h = Math.floor(sec / 3600), m = Math.floor((sec % 3600) / 60), s = sec % 60;
  const mm = h ? String(m).padStart(2, '0') : String(m);
  return (h ? h + ':' : '') + mm + ':' + String(s).padStart(2, '0');
}
function sepOf(p) { return p.includes('\\') && !p.includes('/') ? '\\' : '/'; }   // Windows nutzt \
function lastSep(p) { return Math.max(p.lastIndexOf('/'), p.lastIndexOf('\\')); }
function dirname(p) { const i = lastSep(p); return i > 0 ? p.slice(0, i) : p.slice(0, i + 1) || '/'; }
function basename(p) { return p.slice(lastSep(p) + 1); }
function safe(s) { return s.replace(/[\\/:*?"<>|]/g, '_').trim(); }
function show(id, on = true) { $(id).classList.toggle('hidden', !on); }
function busy(on) { document.body.classList.toggle('busy', on); }
let toastTimer;
function toast(msg) {
  const t = $('toast'); t.textContent = msg; t.classList.remove('hidden');
  clearTimeout(toastTimer); toastTimer = setTimeout(() => t.classList.add('hidden'), 5000);
}

// ---------------------------------------------------------------- Arbeitsanzeige
let workTimer = null, workT0 = 0;
function working(on, title = '', sub = '') {
  const el = $('working');
  clearInterval(workTimer);
  if (!on) { el.classList.add('hidden'); return; }
  $('workTitle').textContent = title; $('workSub').textContent = sub;
  workT0 = Date.now(); $('workTime').textContent = '0 s';
  el.classList.remove('hidden');
  workTimer = setInterval(() => { $('workTime').textContent = Math.floor((Date.now() - workT0) / 1000) + ' s'; }, 500);
}

// ---------------------------------------------------------------- Datei laden
async function chooseFile() {
  const p = await dialog.open({
    multiple: false,
    filters: [{ name: 'Audio', extensions: ['wav', 'flac', 'aiff', 'aif', 'mp3', 'm4a', 'ogg', 'opus'] }],
  });
  if (p) loadFile(p);
}

async function loadFile(path) {
  if (S.play) endPlay();
  busy(true);
  working(true, 'Reading your recording ...', 'Long files take a few seconds. Cutty is working, not frozen.');
  $('dropTitle').textContent = 'Reading ' + basename(path) + ' ...';
  try {
    const a = await invoke('analyze', { path });
    Object.assign(S, {
      path, name: basename(path), duration: a.duration, peaks: a.peaks,
      start: a.start, end: a.end, cuts: [a.start, a.end], titles: [], lengths: [],
      cover: '', candidates: [], sel: -1, parent: dirname(path),
    });
    $('drop').classList.add('loaded');
    $('dropTitle').textContent = S.name;
    $('dropSub').textContent = fmt(a.duration) + ' long, music from ' + fmt(a.start) + ' to ' + fmt(a.end);
    $('choose').textContent = 'Change';
    show('info'); show('wave'); show('tracks', false); show('bar', false);
    show('cands', false); show('manual', false); show('done', false);
    $('warns').innerHTML = '';
    $('dur').textContent = fmt(a.end - a.start) + ' of music';
    // Name der Datei als Vorschlag, wenn sie wie "Interpret - Album" aussieht
    const m = S.name.replace(/\.[^.]+$/, '').match(/^(.+?)\s+-\s+(.+)$/);
    if (m && !$('artist').value) { $('artist').value = m[1]; $('album').value = m[2]; }
    requestAnimationFrame(draw);
    measureLoud();
  } catch (e) {
    $('dropTitle').textContent = 'Drop your recording here';
    toast(String(e));
  } finally { busy(false); working(false); }
}

// ---------------------------------------------------------------- Lautstärke
const TARGET = -14;
function gainDb() {
  if (!S.loudOn || S.lufs == null || !isFinite(S.lufs)) return 0;
  return Math.round((TARGET - S.lufs) * 10) / 10;
}
function showLoud() {
  const el = $('loudInfo');
  $('loudOn').classList.toggle('sel', S.loudOn);
  $('loudOff').classList.toggle('sel', !S.loudOn);
  if (S.lufs == null) { el.textContent = 'Measuring loudness ...'; return; }
  if (!isFinite(S.lufs)) { el.textContent = 'Could not measure loudness.'; return; }
  let t = `Now ${S.lufs.toFixed(1)} LUFS · peak ${S.tp.toFixed(1)} dB`;
  const g = gainDb();
  if (S.loudOn) {
    t += Math.abs(g) < 0.1 ? ' · already right' : ` → ${g > 0 ? '+' : ''}${g.toFixed(1)} dB to reach ${TARGET} LUFS`;
    if (g > 0 && S.tp + g > -1.5) t += ' (peaks get limited)';
  }
  el.textContent = t;
}
async function measureLoud() {
  S.lufs = null; showLoud();
  try {
    const m = await invoke('measure', { path: S.path, start: S.start, end: S.end });
    S.lufs = m.lufs; S.tp = m.peak;
  } catch (e) { S.lufs = -Infinity; }
  showLoud();
}

// ---------------------------------------------------------------- Album suchen
async function find() {
  const artist = $('artist').value.trim(), album = $('album').value.trim();
  if (!S.path) return toast('Load a recording first.');
  if (!artist || !album) return toast('Please fill in artist and album.');
  $('find').disabled = true; busy(true); $('status').textContent = '';
  $('find').textContent = 'Searching ...';
  working(true, 'Searching for your album ...', 'Asking MusicBrainz. This can take up to a minute. Cutty is working, not frozen.');
  try {
    const c = await invoke('lookup', { artist, album, target: S.end - S.start });
    S.candidates = c;
    show('manual', true);
    if (!c.length) { $('status').textContent = 'Nothing found.'; show('cands', false); return; }
    $('status').textContent = '';
    renderChips();
    await choose(0);
  } catch (e) {
    $('status').textContent = ''; toast(String(e));
  } finally { $('find').disabled = false; $('find').textContent = 'Find album'; busy(false); working(false); }
}

function renderChips() {
  const box = $('cands'); box.innerHTML = ''; show('cands', true);
  const target = S.end - S.start;
  S.candidates.forEach((c, i) => {
    const match = Math.max(0, Math.round(100 - Math.abs(c.total - target) / target * 100));
    const b = document.createElement('button');
    b.className = 'chip' + (i === S.sel ? ' sel' : '');
    b.innerHTML = `${c.tracks.length} songs · ${c.date.slice(0, 4) || '?'} · ${fmt(c.total)}<small>${match}% fit</small>`;
    b.onclick = () => choose(i);
    box.appendChild(b);
  });
}

async function choose(i) {
  const c = S.candidates[i]; if (!c) return;
  S.sel = i; renderChips(); busy(true);
  try {
    S.titles = c.tracks.map((t) => t.title);
    if (!$('year').value) $('year').value = c.date.slice(0, 4);
    await replan(c.tracks.map((t) => t.len));
    S.cover = '';
    $('coverImg').classList.add('hidden');
    invoke('cover', { id: c.id, rg: c.rg }).then((d) => {
      if (d && S.sel === i) { S.cover = d; $('coverImg').src = d; $('coverImg').classList.remove('hidden'); }
    });
  } catch (e) { toast(String(e)); } finally { busy(false); }
}

async function evenSplit() {
  const n = Math.max(1, Math.min(60, parseInt($('evenN').value, 10) || 1));
  S.sel = -1; renderChips();
  S.titles = Array.from({ length: n }, (_, i) => 'Track ' + String(i + 1).padStart(2, '0'));
  S.cover = ''; $('coverImg').classList.add('hidden');
  try { await replan(Array(n).fill((S.end - S.start) / n)); } catch (e) { toast(String(e)); }
}

async function replan(lengths) {
  S.lengths = lengths;
  const p = await invoke('plan', { lengths, start: S.start, end: S.end, gapless: S.gapless });
  S.cuts = p.cuts;
  const guesses = p.warnings.filter((w) => w.includes('guess')).length;
  let html = p.warnings.map((w) => `<div>${w}</div>`).join('');
  if (!S.gapless && lengths.length > 2 && guesses >= Math.max(2, Math.round(lengths.length * 0.4))) {
    html += '<div class="hint-warn">Many cuts have no clear gap. If your songs run into each other, switch on "no gaps" above.</div>';
  }
  $('warns').innerHTML = html;
  renderTracks(); draw();
}

// ---------------------------------------------------------------- Songliste
function renderTracks() {
  show('tracks', true); show('bar', true);
  const a = $('artist').value.trim(), al = $('album').value.trim();
  $('albumTitle').textContent = al || 'Songs';
  $('albumSub').textContent = (a ? a + ' · ' : '') + S.titles.length + ' songs';
  const ol = $('list'); ol.innerHTML = '';
  S.titles.forEach((t, i) => {
    const li = document.createElement('li');
    li.innerHTML = `<span class="no" style="background:${COLORS[i % COLORS.length]}">${i + 1}</span>
      <input value="" spellcheck="false"><span class="time" id="t${i}"></span>
      <button class="play" title="Play this song">▶</button>`;
    li.querySelector('.play').onclick = () => playSong(i);
    const inp = li.querySelector('input'); inp.value = t;
    inp.oninput = () => { S.titles[i] = inp.value; };
    ol.appendChild(li);
  });
  updateTimes(); updateOut();
}
function updateTimes() {
  S.titles.forEach((_, i) => {
    const el = $('t' + i); if (!el) return;
    el.textContent = `${fmt(S.cuts[i] - S.start)} · ${fmt(S.cuts[i + 1] - S.cuts[i])}`;
  });
}
function outFolderName() {
  const a = $('artist').value.trim() || 'Artist', al = $('album').value.trim() || 'Album', y = $('year').value.trim();
  return safe(`${a} - ${al}`) + (y ? ` (${y})` : '');
}
function updateOut() {
  S.outdir = S.parent.replace(/[\\/]$/, '') + sepOf(S.parent) + outFolderName();
  $('outPath').textContent = S.outdir.length > 58 ? '...' + S.outdir.slice(-55) : S.outdir;
}

// ---------------------------------------------------------------- Wellenform
const cv = $('canvas'); const ctx = cv.getContext('2d');
function draw() {
  if (!S.peaks.length) return;
  const dpr = window.devicePixelRatio || 1;
  const W = cv.clientWidth, H = cv.clientHeight;
  if (!W || !H) return;
  cv.width = W * dpr; cv.height = H * dpr; ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
  ctx.clearRect(0, 0, W, H);
  const N = S.peaks.length, pitch = 5, bars = Math.floor(W / pitch), mid = H / 2;
  const x2t = (x) => (x / W) * S.duration;
  const segOf = (t) => {
    if (t < S.cuts[0] || t > S.cuts[S.cuts.length - 1]) return -1;
    for (let i = 0; i < S.cuts.length - 1; i++) if (t < S.cuts[i + 1]) return i;
    return S.cuts.length - 2;
  };
  for (let b = 0; b < bars; b++) {
    const i0 = Math.floor(b * N / bars), i1 = Math.max(i0 + 1, Math.floor((b + 1) * N / bars));
    let m = 0; for (let i = i0; i < i1; i++) m = Math.max(m, S.peaks[i]);
    const h = Math.max(3, Math.pow(m, 0.55) * (H - 36));
    const t = x2t(b * pitch + 2);
    const seg = segOf(t);
    ctx.fillStyle = seg < 0 ? '#4A4955' : COLORS[seg % COLORS.length];
    const x = b * pitch, w = 3;
    roundRect(ctx, x, mid - h / 2, w, h, 1.5); ctx.fill();
  }
  // Nummern
  ctx.font = '800 13px system-ui'; ctx.textBaseline = 'top';
  for (let i = 0; i < S.cuts.length - 1; i++) {
    const x = (S.cuts[i] / S.duration) * W, x2 = (S.cuts[i + 1] / S.duration) * W;
    if (x2 - x > 26 && S.titles.length > 1) {
      ctx.fillStyle = 'rgba(255,255,255,.85)'; ctx.fillText(String(i + 1), x + 9, 8);
    }
  }
  // Griffe
  S.cuts.forEach((c, i) => {
    const x = (c / S.duration) * W, edge = i === 0 || i === S.cuts.length - 1;
    ctx.fillStyle = '#fff'; ctx.fillRect(x - 1.5, 0, 3, H);
    ctx.beginPath(); ctx.arc(x, mid, edge ? 11 : 13, 0, Math.PI * 2);
    ctx.fillStyle = i === S.hsel ? '#FF6B4A' : (edge ? '#FFD23F' : '#fff'); ctx.fill();
    ctx.lineWidth = 3; ctx.strokeStyle = '#1C1B22'; ctx.stroke();
    ctx.fillStyle = '#1C1B22'; ctx.beginPath();
    ctx.moveTo(x - 2, mid - 4); ctx.lineTo(x - 6, mid); ctx.lineTo(x - 2, mid + 4);
    ctx.moveTo(x + 2, mid - 4); ctx.lineTo(x + 6, mid); ctx.lineTo(x + 2, mid + 4);
    ctx.strokeStyle = '#1C1B22'; ctx.lineWidth = 2; ctx.stroke();
  });
  if (S.play) {
    const x = (playPos() / S.duration) * W;
    ctx.fillStyle = '#FF6B4A'; ctx.fillRect(x - 2, 0, 4, H);
    ctx.beginPath(); ctx.moveTo(x - 8, 0); ctx.lineTo(x + 8, 0); ctx.lineTo(x, 12); ctx.closePath(); ctx.fill();
  }
}
function roundRect(c, x, y, w, h, r) {
  c.beginPath(); c.moveTo(x + r, y); c.arcTo(x + w, y, x + w, y + h, r); c.arcTo(x + w, y + h, x, y + h, r);
  c.arcTo(x, y + h, x, y, r); c.arcTo(x, y, x + w, y, r); c.closePath();
}

let drag = -1, moved = false, downX = 0;
function hit(x) {
  const W = cv.clientWidth; let best = -1, bd = 14;
  S.cuts.forEach((c, i) => { const d = Math.abs((c / S.duration) * W - x); if (d < bd) { bd = d; best = i; } });
  return best;
}
cv.addEventListener('pointerdown', (e) => {
  downX = e.offsetX; moved = false;
  const h = hit(e.offsetX);
  if (h >= 0) { drag = h; S.hsel = h; cv.setPointerCapture(e.pointerId); draw(); }
});
cv.addEventListener('pointermove', (e) => {
  const W = cv.clientWidth;
  if (drag < 0) { cv.style.cursor = hit(e.offsetX) >= 0 ? 'ew-resize' : 'pointer'; return; }
  if (Math.abs(e.offsetX - downX) > 2) moved = true;
  let t = (e.offsetX / W) * S.duration;
  const lo = drag > 0 ? S.cuts[drag - 1] + 1 : 0;
  const hi = drag < S.cuts.length - 1 ? S.cuts[drag + 1] - 1 : S.duration;
  t = Math.min(hi, Math.max(lo, t));
  S.cuts[drag] = t;
  if (drag === 0) S.start = t;
  if (drag === S.cuts.length - 1) S.end = t;
  updateTimes(); draw();
});
cv.addEventListener('pointerup', (e) => {
  if (drag >= 0) { const d = drag; drag = -1; playCut(d); }       // nach dem Loslassen den Schnitt anhören
  else if (!moved) playFrom((e.offsetX / cv.clientWidth) * S.duration); // Klick ins Bild: ab hier abspielen
});
cv.addEventListener('pointercancel', () => { drag = -1; });

// ---------------------------------------------------------------- Vorhören
const PRE = 4; // Sekunden vor und nach dem Schnitt
function playPos() { return S.play.from + Math.max(0, (performance.now() - S.play.t0) / 1000); }
async function startPlay(from, dur, key) {
  from = Math.max(0, Math.min(from, S.duration - 0.5));
  dur = Math.max(0.5, Math.min(dur, S.duration - from));
  try { await invoke('play', { path: S.path, start: from, dur, gain: gainDb() }); }
  catch (e) { return toast(String(e)); }
  S.play = { from, dur, key, t0: performance.now() + 250 }; // ffplay braucht ca. 0,25 s zum Starten
  show('stopBtn', true); markPlaying(); tick();
}
function tick() {
  if (!S.play) return;
  if (playPos() > S.play.from + S.play.dur + 0.3) { endPlay(false); return; }
  draw(); requestAnimationFrame(tick);
}
function endPlay(kill = true) {
  if (kill) invoke('stop');
  S.play = null; show('stopBtn', false); markPlaying(); draw();
}
function markPlaying() {
  document.querySelectorAll('.play').forEach((b, i) => {
    const on = S.play && S.play.key === 'song' + i;
    b.textContent = on ? '■' : '▶'; b.classList.toggle('on', !!on);
  });
}
function playCut(i) { S.hsel = i; draw(); startPlay(S.cuts[i] - PRE, PRE * 2, 'cut' + i); }
function playFrom(t) { startPlay(t, 120, 'free'); }
function playSong(i) {
  if (S.play && S.play.key === 'song' + i) return endPlay();
  startPlay(S.cuts[i], S.cuts[i + 1] - S.cuts[i], 'song' + i);
}
let nudgeTimer;
document.addEventListener('keydown', (e) => {
  if (e.target.tagName === 'INPUT') return;
  if (e.code === 'Escape' || (e.code === 'Space' && S.play)) { e.preventDefault(); endPlay(); return; }
  if (e.code === 'Space' && S.hsel >= 0) { e.preventDefault(); playCut(S.hsel); return; }
  if ((e.code === 'ArrowLeft' || e.code === 'ArrowRight') && S.hsel >= 0) {
    e.preventDefault();
    const i = S.hsel, step = (e.shiftKey ? 0.5 : 0.05) * (e.code === 'ArrowLeft' ? -1 : 1);
    const lo = i > 0 ? S.cuts[i - 1] + 1 : 0, hi = i < S.cuts.length - 1 ? S.cuts[i + 1] - 1 : S.duration;
    S.cuts[i] = Math.min(hi, Math.max(lo, S.cuts[i] + step));
    if (i === 0) S.start = S.cuts[0];
    if (i === S.cuts.length - 1) S.end = S.cuts[i];
    updateTimes(); draw();
    clearTimeout(nudgeTimer); nudgeTimer = setTimeout(() => playCut(i), 350);
  }
});
$('stopBtn').onclick = () => endPlay();

new ResizeObserver(() => draw()).observe(cv);

// ---------------------------------------------------------------- Export
async function doExport() {
  if (!S.titles.length) return toast('Find the album first.');
  const artist = $('artist').value.trim(), album = $('album').value.trim();
  if (!artist || !album) return toast('Please fill in artist and album.');
  updateOut();
  show('bar', false); show('progress', true); busy(true);
  $('progTitle').textContent = 'Cutting ...'; $('progFill').style.width = '2%'; $('progName').textContent = '';
  try {
    const dir = await invoke('export_songs', {
      args: {
        input: S.path, outdir: S.outdir, artist, album, year: $('year').value.trim(),
        titles: S.titles, cuts: S.cuts, cover: S.cover || null, gain: gainDb(),
      },
    });
    S.outdir = dir;
    show('progress', false); show('done', true);
    $('doneSub').textContent = S.titles.length + ' songs saved to ' + dir + (gainDb() ? ` (loudness set to ${TARGET} LUFS)` : '');
  } catch (e) {
    show('progress', false); show('bar', true); toast(String(e));
  } finally { busy(false); }
}

// ---------------------------------------------------------------- Verdrahtung
$('choose').onclick = chooseFile;
$('gapless').onclick = async () => {
  S.gapless = !S.gapless;
  $('gapless').setAttribute('aria-checked', String(S.gapless));
  if (S.lengths.length) { try { await replan(S.lengths); } catch (e) { toast(String(e)); } }
};
$('loudOn').onclick = () => { S.loudOn = true; showLoud(); };
$('loudOff').onclick = () => { S.loudOn = false; showLoud(); };
$('find').onclick = find;
$('evenGo').onclick = evenSplit;
$('export').onclick = doExport;
$('changeDir').onclick = async () => {
  const d = await dialog.open({ directory: true, defaultPath: S.parent });
  if (d) { S.parent = d; updateOut(); }
};
$('openDir').onclick = () => invoke('reveal', { path: S.outdir });
$('again').onclick = () => {
  show('done', false); show('tracks', false); show('wave', false); show('info', false); show('bar', false);
  $('drop').classList.remove('loaded');
  $('dropTitle').textContent = 'Drop your recording here';
  $('dropSub').textContent = 'WAV, FLAC, MP3 and more';
  $('choose').textContent = 'Choose file';
  $('artist').value = ''; $('album').value = ''; $('year').value = '';
  S.path = ''; S.peaks = [];
};
['artist', 'album', 'year'].forEach((id) => $(id).addEventListener('input', () => {
  if (S.titles.length) { updateOut(); $('albumTitle').textContent = $('album').value.trim() || 'Songs'; }
}));
['artist', 'album'].forEach((id) => $(id).addEventListener('keydown', (e) => { if (e.key === 'Enter') find(); }));

listen('status', (e) => {
  $('status').textContent = '';
  if (!$('working').classList.contains('hidden')) $('workSub').textContent = e.payload + ' (this can take a while)';
});
listen('progress', (e) => {
  const { i, n, name } = e.payload;
  $('progFill').style.width = Math.round((i / n) * 100) + '%';
  $('progTitle').textContent = `Cutting ... ${i} of ${n}`;
  $('progName').textContent = name;
});
listen('tauri://drag-enter', () => $('drop').classList.add('over'));
listen('tauri://drag-leave', () => $('drop').classList.remove('over'));
listen('tauri://drag-drop', (e) => {
  $('drop').classList.remove('over');
  const p = e.payload && e.payload.paths && e.payload.paths[0];
  if (p) loadFile(p);
});

invoke('startup_file').then((p) => { if (p) loadFile(p); });
