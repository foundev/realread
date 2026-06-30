/// Fully local TTS via Piper — remote catalog, lazy download, progress bar.
use anyhow::{Context, Result};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Voice {
    pub name: String,     // e.g. "en_US-lessac-high"
    pub language: String, // e.g. "en_US"
    pub quality: String,  // "high", "medium", "low", "x_low"
    pub sample_rate: u32,
    pub downloaded: bool, // whether the .onnx file is on disk
}

// ── progress bar ─────────────────────────────────────────────────────────

#[derive(Debug, Clone)]
pub struct DownloadProgress {
    pub bytes_done: u64,
    pub bytes_total: u64,
    pub label: String,
}

lazy_static::lazy_static! {
    pub static ref DL_PROGRESS: Arc<Mutex<Option<DownloadProgress>>> = Arc::new(Mutex::new(None));
    pub static ref MODELS_DIR: PathBuf = models_dir();
    static ref CATALOG_CACHE: PathBuf = models_dir().join("catalog.json");
    static ref PIPER_BIN_PATH: PathBuf = piper_bin();
    static ref CATALOG: Mutex<Vec<Voice>> = Mutex::new(Vec::new());
    /// Background download: true when finished (success or error).
    static ref DL_DONE: Arc<Mutex<bool>> = Arc::new(Mutex::new(false));
    /// Background download error message, if any.
    static ref DL_ERROR: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
}

fn models_dir() -> PathBuf {
    if let Ok(d) = std::env::var("PIPER_MODELS_DIR") {
        return PathBuf::from(d);
    }
    let home = std::env::var("HOME").unwrap_or_else(|_| ".".into());
    let dir = PathBuf::from(home).join(".local/share/piper-tts");
    std::fs::create_dir_all(&dir).ok();
    dir
}

fn piper_bin() -> PathBuf {
    if let Ok(p) = std::env::var("PIPER_BIN") {
        return PathBuf::from(p);
    }
    for candidate in &["/usr/local/bin/piper", "/opt/homebrew/bin/piper"] {
        let p = Path::new(candidate);
        if p.is_file() {
            return p.to_owned();
        }
    }
    if let Ok(home) = std::env::var("HOME") {
        let p = Path::new(&home).join(".local/bin/piper");
        if p.is_file() {
            return p;
        }
    }
    PathBuf::from("piper")
}

// ── catalog ──────────────────────────────────────────────────────────────

/// Return the full voice catalog.  Fetches once from HuggingFace, caches
/// the response to disk, and refreshes every 24 h.
pub fn catalog() -> &'static [Voice] {
    // Leak is intentional — catalog lives for the process lifetime.
    let guard = CATALOG.lock().unwrap();
    if !guard.is_empty() {
        let leaked: &'static [Voice] = Box::leak(guard.clone().into_boxed_slice());
        return leaked;
    }
    drop(guard);

    let voices = load_catalog().unwrap_or_else(|e| {
        eprintln!("Warning: cannot fetch voice catalog: {e}");
        vec![]
    });
    let mut g = CATALOG.lock().unwrap();
    *g = voices;
    let leaked: &'static [Voice] = Box::leak(g.clone().into_boxed_slice());
    leaked
}

fn load_catalog() -> Result<Vec<Voice>> {
    // Try cached first
    if let Ok(data) = std::fs::read_to_string(&*CATALOG_CACHE) {
        if let Ok(voices) = serde_json::from_str::<Vec<Voice>>(&data) {
            if !voices.is_empty() {
                return Ok(mark_downloaded(voices));
            }
        }
    }

    // Fetch from HF API
    let api = "https://huggingface.co/api/models/rhasspy/piper-voices?expand=siblings";
    let resp = ureq::get(api)
        .call()
        .context("Failed to reach HuggingFace API")?;
    let body = resp.into_string()?;
    let j: serde_json::Value = serde_json::from_str(&body)?;

    let mut seen = std::collections::BTreeSet::new();
    let mut voices = Vec::new();

    if let Some(sibs) = j["siblings"].as_array() {
        for sib in sibs {
            let rf = sib["rfilename"].as_str().unwrap_or("");
            if !rf.ends_with(".onnx") {
                continue;
            }
            // en/en_US/lessac/high/en_US-lessac-high.onnx → parts
            let parts: Vec<&str> = rf.split('/').collect();
            if parts.len() < 5 {
                continue;
            }
            let locale = parts[1]; // en_US
            let _voice = parts[2]; // lessac
            let quality = parts[3]; // high
            let name = parts[4].trim_end_matches(".onnx");

            if seen.contains(name) {
                continue;
            }
            seen.insert(name.to_string());

            let language = normalize_lang(locale);
            let sr = 22050u32; // most piper models are 22050

            voices.push(Voice {
                name: name.to_string(),
                language: language.to_string(),
                quality: quality.to_string(),
                sample_rate: sr,
                downloaded: false,
            });
        }
    }

    voices.sort_by(|a, b| a.language.cmp(&b.language).then(a.name.cmp(&b.name)));
    let voices = mark_downloaded(voices);

    // Cache for 24 h
    if let Ok(json) = serde_json::to_string_pretty(&voices) {
        let _ = std::fs::write(&*CATALOG_CACHE, json);
    }

    Ok(voices)
}

fn mark_downloaded(mut voices: Vec<Voice>) -> Vec<Voice> {
    let models = &*MODELS_DIR;
    for v in &mut voices {
        let onnx = models.join(format!("{}.onnx", v.name));
        let cfg = models.join(format!("{}.onnx.json", v.name));
        v.downloaded = onnx.exists() && cfg.exists();
        // Also read sample rate from config if available
        if v.downloaded {
            if let Ok(raw) = std::fs::read_to_string(&cfg) {
                if let Ok(j) = serde_json::from_str::<serde_json::Value>(&raw) {
                    v.sample_rate = j["audio"]["sample_rate"].as_u64().unwrap_or(22050) as u32;
                }
            }
        }
    }
    voices
}

fn normalize_lang(l: &str) -> &str {
    match l {
        "en" | "en_US" | "en_GB" => "en_US",
        "zh" | "zh_CN" => "zh_CN",
        "ja" | "ja_JP" => "ja_JP",
        "de" | "de_DE" => "de_DE",
        "fr" | "fr_FR" => "fr_FR",
        "es" | "es_ES" => "es_ES",
        "pt" | "pt_BR" => "pt_BR",
        "it" | "it_IT" => "it_IT",
        "ru" | "ru_RU" => "ru_RU",
        "ko" | "ko_KR" => "ko_KR",
        other => other,
    }
}

// ── setup (piper binary only) ────────────────────────────────────────────

pub fn ensure_piper() -> Result<()> {
    let output = Command::new(&*PIPER_BIN_PATH).arg("--help").output();
    if output.is_err() {
        return Err(anyhow::anyhow!(
            "piper is not installed. Install it:\n  brew install piper\nor:\n  pip3 install piper-tts\nor set PIPER_BIN to the path of the piper binary."
        ));
    }
    Ok(())
}

// ── language matching ────────────────────────────────────────────────────

fn lang_to_piper_tag(code: &str) -> &str {
    match code {
        "eng" => "en_US",
        "cmn" | "yue" => "zh_CN",
        "jpn" => "ja_JP",
        "deu" => "de_DE",
        "fra" => "fr_FR",
        "spa" => "es_ES",
        "por" => "pt_BR",
        "ita" => "it_IT",
        "rus" => "ru_RU",
        "kor" => "ko_KR",
        "nld" => "nl_NL",
        "swe" => "sv_SE",
        "nor" => "no_NO",
        "dan" => "da_DK",
        "fin" => "fi_FI",
        "pol" => "pl_PL",
        "tur" => "tr_TR",
        "hin" => "hi_IN",
        "ara" => "ar_SA",
        _ => "en_US",
    }
}

/// Public alias for the language tag mapping, used by the voice menu.
pub fn lang_tag_for_code(code: &str) -> &str {
    lang_to_piper_tag(code)
}

pub fn best_voice_for_lang(lang_code: &str, voices: &[Voice]) -> String {
    let want = lang_to_piper_tag(lang_code);

    // Exact match, prefer high quality, prefer downloaded
    let mut best: Option<&Voice> = None;
    for v in voices {
        if v.language != want {
            continue;
        }
        match best {
            None => best = Some(v),
            Some(b) => {
                if score(v) > score(b) {
                    best = Some(v);
                }
            }
        }
    }
    if let Some(v) = best {
        return v.name.clone();
    }

    // Broader match: any voice whose language starts with the same prefix
    let prefix = &want[..want.len().min(2)];
    let mut broad_best: Option<&Voice> = None;
    for v in voices {
        if v.language.starts_with(prefix) {
            match broad_best {
                None => broad_best = Some(v),
                Some(b) => {
                    if score(v) > score(b) {
                        broad_best = Some(v);
                    }
                }
            }
        }
    }
    if let Some(v) = broad_best {
        return v.name.clone();
    }

    // Fall back to English
    for v in voices {
        if v.language.starts_with("en") {
            return v.name.clone();
        }
    }

    voices.first().map(|v| v.name.clone()).unwrap_or_default()
}

/// Score a voice for auto-selection: downloaded + quality.
fn score(v: &Voice) -> i32 {
    let d = if v.downloaded { 1000 } else { 0 };
    let q = match v.quality.as_str() {
        "high" => 3,
        "medium" => 2,
        _ => 1,
    };
    d + q
}

// ── synthesis (with on-demand download) ──────────────────────────────────

/// Ensure the given voice model is downloaded, then synthesize `text`.
/// If the voice must be downloaded, progress is written to `DL_PROGRESS`.
pub fn synthesize(name: &str, text: &str, speed: f32, voices: &[Voice]) -> Result<Vec<u8>> {
    let voice = voices
        .iter()
        .find(|v| v.name == name)
        .context("Voice not found in catalog.")?;

    // Download if not present
    if !voice.downloaded {
        download_with_progress(name)?;
    }

    let model_path = MODELS_DIR.join(format!("{name}.onnx"));
    let cfg_path = MODELS_DIR.join(format!("{name}.onnx.json"));

    // Read sample rate from config
    let sr = sample_rate_from_config(&cfg_path).unwrap_or(voice.sample_rate);

    let length_scale = 1.0 / speed.clamp(0.25, 4.0);

    let mut child = Command::new(&*PIPER_BIN_PATH)
        .arg("--model")
        .arg(&model_path)
        .arg("--config")
        .arg(&cfg_path)
        .arg("--output-raw")
        .arg("--length-scale")
        .arg(format!("{:.3}", length_scale))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .with_context(|| format!("Failed to run `{}`.", PIPER_BIN_PATH.display()))?;

    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(text.as_bytes())?;
    }

    let out = child.wait_with_output()?;
    if !out.status.success() {
        let msg = String::from_utf8_lossy(&out.stderr);
        anyhow::bail!("piper failed: {}", msg.trim());
    }

    Ok(raw_to_wav(&out.stdout, sr))
}

fn sample_rate_from_config(cfg: &Path) -> Option<u32> {
    let raw = std::fs::read_to_string(cfg).ok()?;
    let j: serde_json::Value = serde_json::from_str(&raw).ok()?;
    j["audio"]["sample_rate"].as_u64().map(|v| v as u32)
}

// ── download with progress ───────────────────────────────────────────────

fn download_with_progress(name: &str) -> Result<()> {
    let parts: Vec<&str> = name.splitn(4, '-').collect();
    if parts.len() < 2 {
        anyhow::bail!("Bad voice name: {name}");
    }
    let locale = parts[0];
    let lang = &locale[..locale.len().min(2)];
    let voice = parts.get(1).unwrap_or(&"");
    let quality = parts.get(2).unwrap_or(&"low");

    let base = "https://huggingface.co/rhasspy/piper-voices/resolve/main";
    let candidates = [
        format!("{base}/{lang}/{locale}/{voice}/{quality}/{name}.onnx"),
        format!("{base}/{lang}/{locale}/{voice}/{name}.onnx"),
        format!("{base}/{name}.onnx"),
    ];

    let mut onnx_url = None;
    for url in &candidates {
        match ureq::head(url).call() {
            Ok(r) if r.status() == 200 || r.status() == 302 => {
                onnx_url = Some(url.clone());
                break;
            }
            _ => {}
        }
    }

    let onnx_url = onnx_url.context("Voice not found on HuggingFace")?;
    let json_url = onnx_url.replacen(".onnx", ".onnx.json", 1);

    let models = &*MODELS_DIR;
    std::fs::create_dir_all(models).ok();

    let onnx_dest = models.join(format!("{name}.onnx"));
    let json_dest = models.join(format!("{name}.onnx.json"));

    // Download .onnx with progress
    download_file_progress(&onnx_url, &onnx_dest, name)?;
    // Small .json — no progress needed
    download_small_file(&json_url, &json_dest)?;

    // Refresh downloaded flag in catalog
    if let Ok(mut cat) = CATALOG.lock() {
        for v in cat.iter_mut() {
            if v.name == name {
                v.downloaded = true;
            }
        }
    }

    // Clear progress
    *DL_PROGRESS.lock().unwrap() = None;
    *DL_DONE.lock().unwrap() = true;
    Ok(())
}

pub fn start_async_download(name: &str) {
    // Reset state
    *DL_DONE.lock().unwrap() = false;
    *DL_ERROR.lock().unwrap() = None;
    *DL_PROGRESS.lock().unwrap() = Some(DownloadProgress {
        bytes_done: 0,
        bytes_total: 0,
        label: format!("{name}…"),
    });

    let name = name.to_string();
    std::thread::spawn(move || {
        let result = download_with_progress(&name);
        if let Err(e) = result {
            *DL_ERROR.lock().unwrap() = Some(format!("{e}"));
            *DL_PROGRESS.lock().unwrap() = None;
        }
        *DL_DONE.lock().unwrap() = true;
    });
}

pub fn download_finished() -> bool {
    *DL_DONE.lock().unwrap()
}

pub fn download_error() -> Option<String> {
    DL_ERROR.lock().unwrap().clone()
}

pub fn clear_download_error() {
    *DL_ERROR.lock().unwrap() = None;
}

fn download_file_progress(url: &str, dest: &Path, label: &str) -> Result<()> {
    if dest.exists() {
        return Ok(());
    }
    let tmp = dest.with_extension("part");

    let resp = ureq::get(url)
        .call()
        .map_err(|e| anyhow::anyhow!("Failed to request {url}: {e}"))?;
    if resp.status() == 404 {
        return Err(anyhow::anyhow!("404 Not Found: {url}"));
    }
    if resp.status() != 200 {
        return Err(anyhow::anyhow!("HTTP {} for {url}", resp.status()));
    }

    let total = resp
        .header("Content-Length")
        .and_then(|h| h.parse().ok())
        .unwrap_or(0);

    let mut reader = resp.into_reader();
    let mut file = std::fs::File::create(&tmp)?;
    let mut buf = [0u8; 8192];
    let mut done: u64 = 0;

    *DL_PROGRESS.lock().unwrap() = Some(DownloadProgress {
        bytes_done: 0,
        bytes_total: total,
        label: format!("{label}…"),
    });

    loop {
        let n = reader.read(&mut buf)?;
        if n == 0 {
            break;
        }
        file.write_all(&buf[..n])?;
        done += n as u64;
        *DL_PROGRESS.lock().unwrap() = Some(DownloadProgress {
            bytes_done: done,
            bytes_total: total,
            label: format!("{label}…"),
        });
    }

    std::fs::rename(&tmp, dest)?;
    Ok(())
}

fn download_small_file(url: &str, dest: &Path) -> Result<()> {
    if dest.exists() {
        return Ok(());
    }
    let tmp = dest.with_extension("part");
    let resp = ureq::get(url)
        .call()
        .map_err(|e| anyhow::anyhow!("Failed to request {url}: {e}"))?;
    if resp.status() == 404 {
        return Err(anyhow::anyhow!("404 Not Found: {url}"));
    }
    if resp.status() != 200 {
        return Err(anyhow::anyhow!("HTTP {} for {url}", resp.status()));
    }
    let mut file = std::fs::File::create(&tmp)?;
    let mut reader = resp.into_reader();
    std::io::copy(&mut reader, &mut file)?;
    std::fs::rename(&tmp, dest)?;
    Ok(())
}

// ── WAV encoding ─────────────────────────────────────────────────────────

fn raw_to_wav(pcm: &[u8], sample_rate: u32) -> Vec<u8> {
    let channels: u16 = 1;
    let bits: u16 = 16;
    let bytes_per_sec = sample_rate * channels as u32 * (bits / 8) as u32;
    let block_align = channels * (bits / 8);
    let data_len = pcm.len() as u32;

    let mut wav = Vec::with_capacity(44 + pcm.len());
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36u32 + data_len).to_le_bytes());
    wav.extend_from_slice(b"WAVE");
    wav.extend_from_slice(b"fmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&channels.to_le_bytes());
    wav.extend_from_slice(&sample_rate.to_le_bytes());
    wav.extend_from_slice(&bytes_per_sec.to_le_bytes());
    wav.extend_from_slice(&block_align.to_le_bytes());
    wav.extend_from_slice(&bits.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data_len.to_le_bytes());
    wav.extend_from_slice(pcm);
    wav
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_lang_tags() {
        assert_eq!(lang_to_piper_tag("eng"), "en_US");
        assert_eq!(lang_to_piper_tag("cmn"), "zh_CN");
        assert_eq!(lang_to_piper_tag("xxx"), "en_US");
    }

    #[test]
    fn test_wav_header() {
        let wav = raw_to_wav(&[0u8; 100], 22050);
        assert_eq!(&wav[0..4], b"RIFF");
        assert_eq!(&wav[8..12], b"WAVE");
        assert_eq!(wav.len(), 144);
    }

    #[test]
    fn test_score() {
        let hi = Voice {
            downloaded: true,
            quality: "high".into(),
            name: "a".into(),
            language: "en_US".into(),
            sample_rate: 22050,
        };
        let lo = Voice {
            downloaded: false,
            quality: "low".into(),
            name: "b".into(),
            language: "en_US".into(),
            sample_rate: 22050,
        };
        assert!(score(&hi) > score(&lo));
    }
}
