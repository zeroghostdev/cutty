#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use base64::{engine::general_purpose::STANDARD as B64, Engine};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
    process::Command,
    sync::mpsc,
    sync::Mutex,
    thread,
    time::Duration,
};
use tauri::{AppHandle, Emitter, State};

const HOP: usize = 160; // 10 ms bei 16 kHz
const FPS: f64 = 100.0;
const UA: &str = "Cutty/0.1 (https://github.com/zeroghostdev/cutty)";

enum AudioCmd {
    Play(Vec<f32>),
    Stop,
}

/// Sender zum Audio-Faden (der Ausgabestrom darf nicht zwischen Fäden wandern).
struct Player(Mutex<Option<mpsc::Sender<AudioCmd>>>);

struct AppState(Mutex<Vec<f32>>); // Leistung pro 10-ms-Frame der geladenen Aufnahme

#[derive(Serialize)]
struct Analysis {
    duration: f64,
    start: f64,
    end: f64,
    peaks: Vec<f32>,
}

#[derive(Serialize, Clone)]
struct TrackInfo {
    title: String,
    len: f64,
}

#[derive(Serialize)]
struct Candidate {
    id: String,
    rg: String,
    title: String,
    date: String,
    tracks: Vec<TrackInfo>,
    total: f64,
}

#[derive(Serialize)]
struct Loud {
    lufs: f64,
    peak: f64,
}

#[derive(Serialize)]
struct Plan {
    cuts: Vec<f64>,
    warnings: Vec<String>,
}

#[derive(Deserialize)]
struct ExportArgs {
    input: String,
    outdir: String,
    artist: String,
    album: String,
    year: String,
    titles: Vec<String>,
    cuts: Vec<f64>,
    cover: Option<String>,
    #[serde(default)]
    gain: f64,
}


// ------------------------------------------------------------ Werkzeuge (ffmpeg, ffplay)

/// Sucht ein Programm: neben Cutty, an üblichen Orten, sonst im PATH.
/// (Mac-Programme mit Fenster erben den PATH der Shell nicht, daher die festen Orte.)
fn find_tool(name: &str) -> PathBuf {
    let ext = if cfg!(windows) { ".exe" } else { "" };
    let exe = format!("{name}{ext}");
    let bundled = format!("cutty-{name}{ext}"); // von Cutty mitgeliefert, neben dem Programm
    if let Ok(me) = std::env::current_exe() {
        if let Some(dir) = me.parent() {
            for n in [&bundled, &exe] {
                let p = dir.join(n);
                if p.is_file() {
                    return p;
                }
            }
        }
    }
    let mut dirs: Vec<String> = vec![
        "/opt/homebrew/bin".into(),
        "/usr/local/bin".into(),
        "/opt/local/bin".into(),
        "/usr/bin".into(),
        "C:\\ffmpeg\\bin".into(),
        "C:\\Program Files\\ffmpeg\\bin".into(),
    ];
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        dirs.push(format!("{local}\\Microsoft\\WinGet\\Links"));
    }
    for d in dirs {
        let p = Path::new(&d).join(&exe);
        if p.is_file() {
            return p;
        }
    }
    PathBuf::from(exe)
}

/// Startet ein Hilfsprogramm, unter Windows ohne aufblitzendes Konsolenfenster.
fn tool(name: &str) -> Command {
    #[allow(unused_mut)]
    let mut c = Command::new(find_tool(name));
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000);
    }
    c
}

const NO_FFMPEG: &str = "ffmpeg was not found. Please reinstall Cutty or put ffmpeg on your PATH.";

// ------------------------------------------------------------ Audio

fn decode(path: &str) -> Result<Vec<f32>, String> {
    let out = tool("ffmpeg")
        .args(["-v", "error", "-i", path, "-ac", "1", "-ar", "16000", "-f", "s16le", "-"])
        .output()
        .map_err(|_| NO_FFMPEG.to_string())?;
    if !out.status.success() {
        return Err(format!(
            "ffmpeg could not read this file: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(out
        .stdout
        .chunks_exact(2)
        .map(|b| i16::from_le_bytes([b[0], b[1]]) as f32 / 32768.0)
        .collect())
}

fn smooth(p: &[f32], sec: f64) -> Vec<f32> {
    let k = ((sec * FPS) as usize).max(1);
    let half = k / 2;
    let mut c = vec![0f64; p.len() + 1];
    for i in 0..p.len() {
        c[i + 1] = c[i] + p[i] as f64;
    }
    (0..p.len())
        .map(|i| {
            let lo = i.saturating_sub(half);
            let hi = (i + half + 1).min(p.len());
            ((c[hi] - c[lo]) / (hi - lo).max(1) as f64) as f32
        })
        .collect()
}

fn to_db(p: &[f32]) -> Vec<f32> {
    p.iter().map(|v| 10.0 * (v + 1e-12).log10()).collect()
}

fn median(v: &[f32]) -> f32 {
    let mut s = v.to_vec();
    s.sort_by(|a, b| a.partial_cmp(b).unwrap());
    s[s.len() / 2]
}

/// Erster und letzter Frame mit echter Musik (nicht das Knacken beim Start/Stopp).
fn trim_bounds(p: &[f32]) -> Result<(usize, usize), String> {
    let db = to_db(&smooth(p, 0.1));
    let w = (0.5 * FPS) as usize;
    if db.len() <= w + 2 {
        return Err("The recording is too short.".into());
    }
    let mut sorted = db.clone();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let p99 = sorted[((sorted.len() - 1) as f64 * 0.99) as usize];
    let thr = (p99 - 45.0).max(-75.0);
    let mut c = vec![0f32; db.len() + 1];
    for i in 0..db.len() {
        c[i + 1] = c[i] + if db[i] > thr { 1.0 } else { 0.0 };
    }
    let frac = |i: usize| (c[i + w] - c[i]) / w as f32;
    let first = (0..db.len() - w).find(|&i| frac(i) > 0.8);
    let last = (0..db.len() - w).rev().find(|&i| frac(i) > 0.8);
    let (mut start, mut end) = match (first, last) {
        (Some(a), Some(b)) => (a, b + w),
        _ => return Err("No music found in this recording.".into()),
    };
    while start > 0 && db[start - 1] > thr {
        start -= 1;
    }
    while end < db.len() && db[end - 1] > thr {
        end += 1;
    }
    Ok((start, end.min(db.len())))
}

/// Leisester Punkt nahe `expected` (in Frames). Gibt die Mitte der leisen Zone zurück.
fn find_cut(db_s: &[f32], expected: f64, window: f64) -> (usize, f32) {
    let lo = (expected - window).max(0.0) as usize;
    let hi = ((expected + window) as usize).min(db_s.len() - 1);
    let mut best = lo;
    let mut best_cost = f32::MAX;
    for i in lo..=hi {
        let cost = db_s[i] + ((i as f64 - expected).abs() / FPS) as f32; // 1 dB pro Sekunde Abstand
        if cost < best_cost {
            best_cost = cost;
            best = i;
        }
    }
    let floor = db_s[best];
    let (mut a, mut b) = (best, best);
    while a > lo && db_s[a - 1] <= floor + 3.0 {
        a -= 1;
    }
    while b < hi && db_s[b + 1] <= floor + 3.0 {
        b += 1;
    }
    ((a + b) / 2, floor)
}

fn plan_cuts(p: &[f32], lengths: &[f64], start: usize, end: usize, gapless: bool) -> (Vec<usize>, Vec<String>) {
    let db_s = to_db(&smooth(p, 0.3));
    if gapless {
        // Lieder gehen ineinander über: den Songlängen folgen, nur klein zur nächsten Delle einrasten
        let total: f64 = lengths.iter().sum();
        let scale = (end.saturating_sub(start)) as f64 / FPS / total;
        let mut cuts = vec![start];
        let mut acc = 0.0;
        for i in 0..lengths.len().saturating_sub(1) {
            acc += lengths[i];
            let exp = start as f64 + acc * scale * FPS;
            let (cut, _) = find_cut(&db_s, exp, 1.2 * FPS);
            let prev = *cuts.last().unwrap();
            cuts.push(cut.max(prev + 1).min(end.saturating_sub(1)));
        }
        cuts.push(end);
        let note = vec!["No-gaps mode: cuts follow the song lengths. Listen to each cut and nudge it if needed.".to_string()];
        return (cuts, note);
    }
    let mut cuts = vec![start];
    let mut warn = Vec::new();
    let mut pos = start;
    for i in 0..lengths.len().saturating_sub(1) {
        let remain = (end.saturating_sub(pos)) as f64 / FPS;
        let sum: f64 = lengths[i..].iter().sum();
        let scale = remain / sum;
        let exp = pos as f64 + lengths[i] * scale * FPS;
        let window = (8.0f64).max(0.05 * lengths[i]) * FPS;
        let (cut, floor) = find_cut(&db_s, exp, window);
        let cut = cut.max(pos + 1).min(end.saturating_sub(1));
        let a = start.max(cut.saturating_sub((20.0 * FPS) as usize));
        let med = if cut > a { median(&db_s[a..cut]) } else { floor };
        if med - floor < 12.0 {
            warn.push(format!("Cut after song {} is a guess (no clear gap).", i + 1));
        } else if ((cut as f64 - exp) / FPS).abs() > 4.0 {
            warn.push(format!("Cut after song {} is far from where I expected it.", i + 1));
        }
        cuts.push(cut);
        pos = cut;
    }
    cuts.push(end);
    (cuts, warn)
}

fn num_after(text: &str, marker: &str, key: &str) -> Option<f64> {
    let i = text.rfind(marker)?;
    let rest = &text[i..];
    let j = rest.find(key)? + key.len();
    rest[j..].split_whitespace().next()?.parse::<f64>().ok()
}

/// Gemessen nach EBU R128: Gesamtlautheit (LUFS) und True Peak (dB) des Bereichs start..end.
fn measure_blocking(path: &str, start: f64, end: f64) -> Result<Loud, String> {
    let out = tool("ffmpeg")
        .args(["-nostats", "-hide_banner", "-ss", &format!("{start:.3}"), "-to", &format!("{end:.3}")])
        .args(["-i", path, "-af", "ebur128=peak=true", "-f", "null", "-"])
        .output()
        .map_err(|_| NO_FFMPEG.to_string())?;
    let text = String::from_utf8_lossy(&out.stderr).to_string();
    let lufs = num_after(&text, "Integrated loudness:", "I:").ok_or("Could not measure loudness.")?;
    let peak = num_after(&text, "True peak:", "Peak:").unwrap_or(0.0);
    Ok(Loud { lufs, peak })
}

// ------------------------------------------------------------ MusicBrainz

static LAST: Mutex<Option<std::time::Instant>> = Mutex::new(None);

/// MusicBrainz erlaubt 1 Anfrage pro Sekunde: nur warten, wenn es nötig ist.
fn throttle(extra_ms: u64) {
    let mut g = LAST.lock().unwrap();
    if let Some(t) = *g {
        let need = Duration::from_millis(1100 + extra_ms);
        let el = t.elapsed();
        if el < need {
            thread::sleep(need - el);
        }
    }
    *g = Some(std::time::Instant::now());
}

fn mb_get(path: &str, q: &[(&str, &str)]) -> Result<Value, String> {
    let url = format!("https://musicbrainz.org/ws/2/{path}");
    for attempt in 0..5u64 {
        throttle(3000 * attempt);
        let mut req = ureq::get(&url).set("User-Agent", UA).query("fmt", "json");
        for (k, v) in q {
            req = req.query(k, v);
        }
        match req.call() {
            Ok(r) => return r.into_json::<Value>().map_err(|e| e.to_string()),
            Err(ureq::Error::Status(c, _)) if (c == 503 || c == 429) && attempt < 4 => continue,
            Err(e) => return Err(format!("MusicBrainz: {e}")),
        }
    }
    Err("MusicBrainz is busy, try again in a minute.".into())
}

fn tracks_of(rel: &Value) -> Vec<TrackInfo> {
    let mut out = Vec::new();
    if let Some(media) = rel["media"].as_array() {
        for m in media {
            if let Some(ts) = m["tracks"].as_array() {
                for t in ts {
                    out.push(TrackInfo {
                        title: t["title"].as_str().unwrap_or("").to_string(),
                        len: t["length"].as_f64().unwrap_or(0.0) / 1000.0,
                    });
                }
            }
        }
    }
    out
}

fn lookup_blocking(app: &AppHandle, artist: &str, album: &str, target: f64) -> Result<Vec<Candidate>, String> {
    let _ = app.emit("status", "Searching MusicBrainz ...");
    let query = format!(
        "artist:\"{}\" AND release:\"{}\"",
        artist.replace('"', ""),
        album.replace('"', "")
    );
    let res = mb_get("release/", &[("query", &query), ("limit", "25")])?;
    let ids: Vec<String> = res["releases"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter(|r| r["status"].as_str().map_or(true, |s| s == "Official"))
                .filter_map(|r| r["id"].as_str().map(String::from))
                .collect()
        })
        .unwrap_or_default();
    let mut out: Vec<Candidate> = Vec::new();
    let mut seen: Vec<Vec<i64>> = Vec::new();
    for (n, id) in ids.iter().enumerate() {
        if out.len() >= 5 || n >= 10 {
            break;
        }
        let _ = app.emit("status", format!("Checking release {} ...", n + 1));
        let rel = match mb_get(
            &format!("release/{id}"),
            &[("inc", "recordings+artist-credits+release-groups")],
        ) {
            Ok(r) => r,
            Err(_) => continue,
        };
        let tracks = tracks_of(&rel);
        if tracks.is_empty() || tracks.iter().any(|t| t.len <= 0.0) {
            continue;
        }
        let key: Vec<i64> = tracks.iter().map(|t| t.len.round() as i64).collect();
        if seen.contains(&key) {
            continue;
        }
        seen.push(key);
        let total: f64 = tracks.iter().map(|t| t.len).sum();
        let close = (total - target).abs() / target < 0.015;
        out.push(Candidate {
            id: id.clone(),
            rg: rel["release-group"]["id"].as_str().unwrap_or("").to_string(),
            title: rel["title"].as_str().unwrap_or("").to_string(),
            date: rel["date"].as_str().unwrap_or("").to_string(),
            tracks,
            total,
        });
        if close {
            break; // passt schon fast genau, weiter suchen kostet nur Zeit
        }
    }
    out.sort_by(|a, b| (a.total - target).abs().partial_cmp(&(b.total - target).abs()).unwrap());
    Ok(out)
}

fn fetch_cover(kind: &str, id: &str) -> Option<String> {
    let url = format!("https://coverartarchive.org/{kind}/{id}/front-500");
    let r = ureq::get(&url).set("User-Agent", UA).call().ok()?;
    let mime = r.content_type().to_string();
    let mut buf = Vec::new();
    r.into_reader().take(8_000_000).read_to_end(&mut buf).ok()?;
    Some(format!("data:{};base64,{}", mime, B64.encode(buf)))
}

// ------------------------------------------------------------ Befehle

#[tauri::command]
async fn analyze(path: String, state: State<'_, AppState>) -> Result<Analysis, String> {
    let x = tauri::async_runtime::spawn_blocking(move || decode(&path))
        .await
        .map_err(|e| e.to_string())??;
    if x.len() < 16000 * 5 {
        return Err("The recording is too short.".into());
    }
    let p: Vec<f32> = x
        .chunks_exact(HOP)
        .map(|c| c.iter().map(|v| v * v).sum::<f32>() / HOP as f32)
        .collect();
    let (start, end) = trim_bounds(&p)?;
    let buckets = 1600usize;
    let n = x.len();
    let mut peaks = Vec::with_capacity(buckets);
    let mut top = 1e-6f32;
    for b in 0..buckets {
        let s = &x[b * n / buckets..((b + 1) * n / buckets).max(b * n / buckets + 1).min(n)];
        let m = s.iter().fold(0f32, |a, v| a.max(v.abs()));
        top = top.max(m);
        peaks.push(m);
    }
    for v in peaks.iter_mut() {
        *v /= top;
    }
    *state.0.lock().unwrap() = p;
    Ok(Analysis {
        duration: n as f64 / 16000.0,
        start: start as f64 / FPS,
        end: end as f64 / FPS,
        peaks,
    })
}

#[tauri::command]
async fn lookup(app: AppHandle, artist: String, album: String, target: f64) -> Result<Vec<Candidate>, String> {
    tauri::async_runtime::spawn_blocking(move || lookup_blocking(&app, &artist, &album, target))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn cover(id: String, rg: String) -> Option<String> {
    tauri::async_runtime::spawn_blocking(move || {
        fetch_cover("release", &id).or_else(|| if rg.is_empty() { None } else { fetch_cover("release-group", &rg) })
    })
    .await
    .ok()
    .flatten()
}

#[tauri::command]
async fn measure(path: String, start: f64, end: f64) -> Result<Loud, String> {
    tauri::async_runtime::spawn_blocking(move || measure_blocking(&path, start, end))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
fn plan(lengths: Vec<f64>, start: f64, end: f64, gapless: bool, state: State<'_, AppState>) -> Result<Plan, String> {
    let p = state.0.lock().unwrap();
    if p.is_empty() || lengths.is_empty() {
        return Err("Load a recording first.".into());
    }
    let (cuts, warnings) = plan_cuts(&p, &lengths, (start * FPS) as usize, (end * FPS) as usize, gapless);
    Ok(Plan {
        cuts: cuts.iter().map(|c| *c as f64 / FPS).collect(),
        warnings,
    })
}

fn safe(s: &str) -> String {
    let t: String = s
        .chars()
        .map(|c| if "\\/:*?\"<>|".contains(c) { '_' } else { c })
        .collect();
    t.trim().to_string()
}

fn export_blocking(app: &AppHandle, a: ExportArgs) -> Result<String, String> {
    let n = a.titles.len();
    if n == 0 || a.cuts.len() != n + 1 {
        return Err("Cuts and titles do not match.".into());
    }
    fs::create_dir_all(&a.outdir).map_err(|e| format!("Cannot create folder: {e}"))?;
    let mut cover_path: Option<String> = None;
    if let Some(c) = &a.cover {
        if let Some(i) = c.find("base64,") {
            if let Ok(bytes) = B64.decode(&c[i + 7..]) {
                let p = Path::new(&a.outdir).join("cover.jpg");
                if fs::write(&p, bytes).is_ok() {
                    cover_path = Some(p.to_string_lossy().to_string());
                }
            }
        }
    }
    for i in 0..n {
        let mut s = a.cuts[i];
        let mut e = a.cuts[i + 1];
        if i == 0 {
            s = (s - 0.15).max(0.0);
        }
        if i == n - 1 {
            e += 0.5;
        }
        let title = if a.titles[i].trim().is_empty() {
            format!("Track {:02}", i + 1)
        } else {
            a.titles[i].trim().to_string()
        };
        let name = format!("{:02} - {}.flac", i + 1, safe(&title));
        let out = Path::new(&a.outdir).join(&name);
        // -ss/-to vor dem Audio-Eingang, sonst schneidet ffmpeg das Cover-Bild (1 Frame) mit weg
        let mut args: Vec<String> = vec![
            "-v".into(), "error".into(), "-y".into(),
            "-ss".into(), format!("{s:.3}"), "-to".into(), format!("{e:.3}"),
            "-i".into(), a.input.clone(),
        ];
        if let Some(cp) = &cover_path {
            args.extend(["-i".into(), cp.clone()]);
        }
        args.extend(["-map".into(), "0:a".into()]);
        if cover_path.is_some() {
            args.extend(
                ["-map", "1:v", "-c:v", "copy", "-disposition:v", "attached_pic"]
                    .iter()
                    .map(|s| s.to_string()),
            );
        }
        args.extend(["-c:a".into(), "flac".into()]);
        if a.gain.abs() > 0.05 {
            // Lautstärke anheben/senken, Spitzen mit Limiter unter ca. -1.5 dB halten
            args.extend([
                "-af".into(),
                format!("volume={:.2}dB,alimiter=limit=0.84:attack=3:release=40:level=disabled", a.gain),
                "-sample_fmt".into(), "s32".into(),
                "-bits_per_raw_sample".into(), "24".into(),
            ]);
        }
        let mut meta = vec![
            format!("title={title}"),
            format!("artist={}", a.artist),
            format!("album_artist={}", a.artist),
            format!("album={}", a.album),
            format!("track={}/{}", i + 1, n),
        ];
        if !a.year.trim().is_empty() {
            meta.push(format!("date={}", a.year.trim()));
        }
        for m in meta {
            args.extend(["-metadata".into(), m]);
        }
        args.push(out.to_string_lossy().to_string());
        let res = tool("ffmpeg")
            .args(&args)
            .output()
            .map_err(|_| NO_FFMPEG.to_string())?;
        if !res.status.success() {
            return Err(format!("ffmpeg failed: {}", String::from_utf8_lossy(&res.stderr).trim()));
        }
        let _ = app.emit("progress", json!({ "i": i + 1, "n": n, "name": name }));
    }
    Ok(a.outdir)
}

#[tauri::command]
async fn export_songs(app: AppHandle, args: ExportArgs) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || export_blocking(&app, args))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
fn startup_file() -> Option<String> {
    std::env::args().skip(1).find(|a| Path::new(a).is_file())
}

/// Startet (einmal) den Audio-Faden mit dem Ausgabegerät und gibt den Sender zurück.
fn audio_sender(p: &Player) -> Result<mpsc::Sender<AudioCmd>, String> {
    let mut g = p.0.lock().unwrap();
    if let Some(tx) = g.as_ref() {
        return Ok(tx.clone());
    }
    let (tx, rx) = mpsc::channel::<AudioCmd>();
    let (ready_tx, ready_rx) = mpsc::channel::<Result<(), String>>();
    thread::spawn(move || {
        let (stream, handle) = match rodio::OutputStream::try_default() {
            Ok(v) => v,
            Err(e) => {
                let _ = ready_tx.send(Err(format!("No audio output found: {e}")));
                return;
            }
        };
        let _keep = stream;
        let _ = ready_tx.send(Ok(()));
        let mut sink: Option<rodio::Sink> = None;
        while let Ok(cmd) = rx.recv() {
            if let Some(s) = sink.take() {
                s.stop();
            }
            if let AudioCmd::Play(samples) = cmd {
                if let Ok(s) = rodio::Sink::try_new(&handle) {
                    s.append(rodio::buffer::SamplesBuffer::new(2, 44100, samples));
                    sink = Some(s);
                }
            }
        }
    });
    match ready_rx.recv() {
        Ok(Ok(())) => {
            *g = Some(tx.clone());
            Ok(tx)
        }
        Ok(Err(e)) => Err(e),
        Err(_) => Err("The audio thread could not start.".into()),
    }
}

/// Ein Stück der Aufnahme als Rohton (Stereo, 44,1 kHz, f32) holen, mit gleicher Lautstärke-Kette wie der Export.
fn decode_clip(path: &str, start: f64, dur: f64, gain: f64) -> Result<Vec<f32>, String> {
    let mut cmd = tool("ffmpeg");
    cmd.args(["-v", "error", "-ss", &format!("{:.3}", start.max(0.0)), "-t", &format!("{:.3}", dur.max(0.1))]);
    cmd.args(["-i", path]);
    if gain.abs() > 0.05 {
        cmd.args(["-af", &format!("volume={gain:.2}dB,alimiter=limit=0.84:attack=3:release=40:level=disabled")]);
    }
    cmd.args(["-ac", "2", "-ar", "44100", "-f", "f32le", "-"]);
    let out = cmd.output().map_err(|_| NO_FFMPEG.to_string())?;
    if !out.status.success() {
        return Err(format!("Could not read the audio: {}", String::from_utf8_lossy(&out.stderr).trim()));
    }
    Ok(out
        .stdout
        .chunks_exact(4)
        .map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]]))
        .collect())
}

#[tauri::command]
async fn play(path: String, start: f64, dur: f64, gain: f64, player: State<'_, Player>) -> Result<(), String> {
    let samples = tauri::async_runtime::spawn_blocking(move || decode_clip(&path, start, dur, gain))
        .await
        .map_err(|e| e.to_string())??;
    let tx = audio_sender(&player)?;
    tx.send(AudioCmd::Play(samples)).map_err(|_| "The audio thread stopped.".to_string())
}

#[tauri::command]
fn stop(player: State<'_, Player>) {
    if let Some(tx) = player.0.lock().unwrap().as_ref() {
        let _ = tx.send(AudioCmd::Stop);
    }
}

#[tauri::command]
fn reveal(path: String) {
    #[cfg(target_os = "windows")]
    let prog = "explorer";
    #[cfg(target_os = "macos")]
    let prog = "open";
    #[cfg(all(unix, not(target_os = "macos")))]
    let prog = "xdg-open";
    let _ = Command::new(prog).arg(path).spawn();
}

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(AppState(Mutex::new(Vec::new())))
        .manage(Player(Mutex::new(None)))
        .invoke_handler(tauri::generate_handler![
            analyze, lookup, cover, plan, measure, export_songs, reveal, startup_file, play, stop
        ])
        .run(tauri::generate_context!())
        .expect("error while running Cutty");
}
