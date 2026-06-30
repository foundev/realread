/// Core application state — local TTS via Piper.
use crate::config::{Settings, Voice};
use crate::lang;
use crate::player::{AudioPlayer, PlaybackState};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusMode {
    Normal,
    VoiceMenu,
}

#[derive(Debug, Clone, PartialEq)]
pub enum GeneratorState {
    Idle,
    Downloading,
    Generating,
    Done,
    Error(String),
}

pub struct App {
    pub text: String,
    pub detected_language: Option<lang::DetectedLanguage>,
    pub player: AudioPlayer,
    pub generator_state: GeneratorState,
    pub wav_bytes: Option<Vec<u8>>,
    pub settings: Settings,
    pub available_voices: Vec<Voice>,
    pub focus: FocusMode,
    pub should_quit: bool,
    pub status_message: Option<String>,
    pub status_timer: u8,
    pub char_count: usize,
    pub word_count: usize,
    pub voice_menu_search: String,
    pub voice_menu_offset: usize,
    /// True when text changed and derived state (stats, language) is stale.
    pub text_dirty: bool,
}

impl App {
    pub fn new(settings: Settings, available_voices: Vec<Voice>) -> Self {
        let player = AudioPlayer::new().unwrap_or_else(|e| {
            eprintln!("Warning: could not initialise audio: {}.", e);
            AudioPlayer::new().ok().unwrap()
        });
        Self {
            text: String::new(),
            detected_language: None,
            player,
            generator_state: GeneratorState::Idle,
            wav_bytes: None,
            settings,
            available_voices,
            focus: FocusMode::Normal,
            should_quit: false,
            status_message: None,
            status_timer: 0,
            char_count: 0,
            word_count: 0,
            voice_menu_search: String::new(),
            voice_menu_offset: 0,
            text_dirty: false,
        }
    }

    pub fn filtered_voices(&self) -> Vec<&Voice> {
        let lang_tag = self
            .detected_language
            .as_ref()
            .map(|l| crate::tts::lang_tag_for_code(l.code))
            .unwrap_or("en_US");
        let search = self.voice_menu_search.to_lowercase();
        self.available_voices
            .iter()
            .filter(|v| {
                v.language == lang_tag
                    && (search.is_empty()
                        || v.name.to_lowercase().contains(&search)
                        || v.quality.to_lowercase().contains(&search))
            })
            .collect()
    }

    pub fn current_voice_label(&self) -> String {
        if self.settings.voice_name.is_empty() {
            return "System Default".into();
        }
        if let Some(v) = self
            .available_voices
            .iter()
            .find(|v| v.name == self.settings.voice_name)
        {
            let d = if v.downloaded { "✓" } else { "⬇" };
            format!("{d} {name} ({qual})", name = v.name, qual = v.quality)
        } else {
            self.settings.voice_name.clone()
        }
    }

    pub fn append_text(&mut self, text: &str) {
        self.text.push_str(text);
        self.text_dirty = true;
    }

    /// Recompute derived state (word/char counts, language detection, and
    /// auto-voice selection) if the text has changed since the last refresh.
    /// Called from `tick` so expensive work runs at most every 200ms instead
    /// of on every keystroke.
    fn refresh_derived(&mut self) {
        if !self.text_dirty {
            return;
        }
        self.text_dirty = false;

        self.update_stats();
        self.detected_language = lang::detect_language(&self.text);
        if let Some(ref lang) = self.detected_language {
            let best = crate::tts::best_voice_for_lang(lang.code, &self.available_voices);
            if !best.is_empty() && best != self.settings.voice_name {
                self.settings.voice_name.clone_from(&best);
                if let Some(p) = self.available_voices.iter().position(|v| v.name == best) {
                    self.settings.voice_index = p;
                }
                self.set_status(&format!("🗣 Auto-voice: {}", self.current_voice_label()));
            }
        }
    }

    pub fn update_stats(&mut self) {
        self.char_count = self.text.chars().count();
        self.word_count = self.text.split_whitespace().count();
    }

    // ── voice menu ────────────────────────────────────────────────────────

    pub fn voice_menu_up(&mut self) {
        let n = self.filtered_voices().len();
        if n == 0 {
            return;
        }
        self.voice_menu_offset = self.voice_menu_offset.saturating_sub(1);
    }

    pub fn voice_menu_down(&mut self) {
        let n = self.filtered_voices().len();
        if n == 0 {
            return;
        }
        self.voice_menu_offset = (self.voice_menu_offset + 1).min(n.saturating_sub(1));
    }

    pub fn voice_menu_confirm(&mut self) {
        let name: Option<String> = self.voice_at(self.voice_menu_offset);
        let Some(name) = name else { return };

        let downloaded = self
            .available_voices
            .iter()
            .any(|v| v.name == name && v.downloaded);

        if downloaded {
            self.select_voice(&name);
            self.focus = FocusMode::Normal;
            self.set_status(&format!(
                "🗣 Voice: {} — press Play",
                self.current_voice_label()
            ));
            return;
        }

        // async download — stay in menu to show progress bar
        self.select_voice(&name);
        self.generator_state = GeneratorState::Downloading;
        crate::tts::start_async_download(&name);
    }

    fn voice_at(&self, off: usize) -> Option<String> {
        self.filtered_voices().get(off).map(|v| v.name.clone())
    }

    fn select_voice(&mut self, name: &str) {
        self.settings.voice_name = name.to_string();
        if let Some(p) = self.available_voices.iter().position(|v| v.name == name) {
            self.settings.voice_index = p;
        }
    }

    // ── speak ─────────────────────────────────────────────────────────────

    pub fn generate_speech(&mut self) {
        if self.text.trim().is_empty() {
            self.set_status("Nothing to read — enter or paste text first.");
            return;
        }

        // Ensure auto-voice/counts reflect the latest text before speaking.
        self.refresh_derived();

        self.player.stop();
        self.wav_bytes = None;

        let voice = self.settings.voice_name.clone();
        let need_dl = self
            .available_voices
            .iter()
            .any(|v| v.name == voice && !v.downloaded);

        if need_dl {
            self.generator_state = GeneratorState::Downloading;
            crate::tts::start_async_download(&voice);
            self.set_status(&format!("⬇ Downloading {voice}… progress shown below"));
            return;
        }

        // already downloaded — run piper now
        self.synth_now();
    }

    fn synth_now(&mut self) {
        self.generator_state = GeneratorState::Generating;
        let voice = self.settings.voice_name.clone();
        let speed = self.settings.speed;
        let text = self.text.clone();
        let voices = self.available_voices.clone();
        match crate::tts::synthesize(&voice, &text, speed, &voices) {
            Ok(wav) => {
                self.generator_state = GeneratorState::Done;
                match self.player.play_bytes(&wav) {
                    Ok(()) => {
                        self.wav_bytes = Some(wav);
                        self.set_status(&format!(
                            "▶ Playing · {} words · {}",
                            self.word_count,
                            self.current_voice_label()
                        ));
                    }
                    Err(e) => {
                        self.generator_state = GeneratorState::Error(format!("Playback: {e}"));
                        self.set_status("Playback failed");
                    }
                }
            }
            Err(e) => {
                self.generator_state = GeneratorState::Error(format!("{e}"));
                self.set_status("TTS synthesis failed");
            }
        }
    }

    /// Called every tick — refresh voice availability after a download.
    /// Playback is not auto-triggered; the user presses Play/Speak.
    pub fn poll_speech_after_download(&mut self) {
        if self.generator_state != GeneratorState::Downloading {
            return;
        }
        if !crate::tts::download_finished() {
            return;
        }
        let err = crate::tts::download_error();
        crate::tts::clear_download_error();
        if let Some(e) = err {
            self.generator_state = GeneratorState::Error(e);
            self.set_status("Download failed");
            return;
        }
        // refresh downloaded flag
        let name = self.settings.voice_name.clone();
        if let Some(v) = self.available_voices.iter_mut().find(|v| v.name == name) {
            let m = &*crate::tts::MODELS_DIR;
            v.downloaded = m.join(format!("{name}.onnx")).exists()
                && m.join(format!("{name}.onnx.json")).exists();
        }
        self.generator_state = GeneratorState::Idle;
        self.focus = FocusMode::Normal;
        self.set_status(&format!(
            "🗣 {} ready — press Play",
            self.current_voice_label()
        ));
    }

    /// ── playlist ─────────────────────────────────────────────────────

    pub fn toggle_play_pause(&mut self) {
        match self.player.state() {
            PlaybackState::Playing => {
                self.player.pause();
                self.set_status("⏸ Paused");
            }
            PlaybackState::Paused => {
                self.player.resume();
                self.set_status("▶ Resumed");
            }
            PlaybackState::Stopped | PlaybackState::Generating => {
                if let Some(ref wav) = self.wav_bytes.clone() {
                    if let Err(e) = self.player.play_bytes(wav) {
                        self.set_status(&format!("Playback failed: {e}"));
                    } else {
                        self.set_status("▶ Playing from start");
                    }
                } else if !self.text.trim().is_empty() {
                    self.generate_speech();
                }
            }
        }
    }

    pub fn stop_playback(&mut self) {
        self.player.stop();
        self.set_status("⏹ Stopped");
    }

    pub fn volume_up(&mut self) {
        let v = (self.player.volume() + 0.1).min(1.0);
        self.player.set_volume(v);
        self.set_status(&format!("🔊 Volume: {:.0}%", v * 100.0));
    }

    pub fn volume_down(&mut self) {
        let v = (self.player.volume() - 0.1).max(0.0);
        self.player.set_volume(v);
        self.set_status(&format!("🔉 Volume: {:.0}%", v * 100.0));
    }

    pub fn speed_up(&mut self) {
        self.settings.speed = (self.settings.speed + 0.25).min(4.0);
        self.set_status(&format!("⚡ Speed: {:.2}x", self.settings.speed));
    }

    pub fn speed_down(&mut self) {
        self.settings.speed = (self.settings.speed - 0.25).max(0.25);
        self.set_status(&format!("🐢 Speed: {:.2}x", self.settings.speed));
    }

    pub fn set_status(&mut self, msg: &str) {
        self.status_message = Some(msg.to_string());
        self.status_timer = 25;
    }

    pub fn tick(&mut self) {
        self.player.update_state();
        self.poll_speech_after_download();
        self.refresh_derived();
        if self.status_timer > 0 {
            self.status_timer -= 1;
            if self.status_timer == 0 {
                self.status_message = None;
            }
        }
    }
}
