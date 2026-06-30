/// Configuration for the TUI read-aloud application — local TTS via Piper.
use anyhow::Result;

pub use crate::tts::Voice;

#[derive(Debug, Clone)]
pub struct Settings {
    pub voice_index: usize,
    pub voice_name: String,
    pub speed: f32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            voice_index: 0,
            voice_name: String::new(),
            speed: 1.0,
        }
    }
}

impl Settings {
    pub fn from_env() -> Result<Self> {
        Ok(Self::default())
    }

    pub fn set_voice_for_language(&mut self, lang_code: &str, voices: &[Voice]) {
        let voice = crate::tts::best_voice_for_lang(lang_code, voices);
        if let Some(idx) = voices.iter().position(|v| v.name == voice) {
            self.voice_index = idx;
            self.voice_name = voice;
        }
    }
}
