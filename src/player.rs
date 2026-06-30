/// Audio playback module.
use anyhow::{Context, Result};
use rodio::{Decoder, OutputStream, OutputStreamHandle, Sink};

/// Playback state as seen from the UI thread.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlaybackState {
    Stopped,
    Playing,
    Paused,
    Generating,
}

fn encode_state(ps: PlaybackState) -> u64 {
    match ps {
        PlaybackState::Stopped => 0,
        PlaybackState::Playing => 1,
        PlaybackState::Paused => 2,
        PlaybackState::Generating => 3,
    }
}

fn decode_state(v: u64) -> PlaybackState {
    match v {
        0 => PlaybackState::Stopped,
        1 => PlaybackState::Playing,
        2 => PlaybackState::Paused,
        3 => PlaybackState::Generating,
        _ => PlaybackState::Stopped,
    }
}

/// Thread-safe audio playback controller.
pub struct AudioPlayer {
    sink: Option<Sink>,
    _stream: OutputStream,
    stream_handle: OutputStreamHandle,
    state: std::sync::atomic::AtomicU64,
    volume: std::sync::atomic::AtomicU64,
}

unsafe impl Send for AudioPlayer {}

impl AudioPlayer {
    /// Create a new audio player, opening the system audio output.
    pub fn new() -> Result<Self> {
        let (stream, stream_handle) =
            OutputStream::try_default().context("Failed to open audio output stream")?;

        Ok(Self {
            sink: None,
            _stream: stream,
            stream_handle,
            state: std::sync::atomic::AtomicU64::new(encode_state(PlaybackState::Stopped)),
            volume: std::sync::atomic::AtomicU64::new(80),
        })
    }

    /// Current playback state.
    pub fn state(&self) -> PlaybackState {
        decode_state(self.state.load(std::sync::atomic::Ordering::Acquire))
    }

    /// Volume as f32 (0.0 – 1.0).
    pub fn volume(&self) -> f32 {
        self.volume.load(std::sync::atomic::Ordering::Acquire) as f32 / 100.0
    }

    /// Set volume (0.0 – 1.0).
    pub fn set_volume(&self, vol: f32) {
        let fixed = (vol.clamp(0.0, 1.0) * 100.0) as u64;
        self.volume
            .store(fixed, std::sync::atomic::Ordering::Release);
        if let Some(ref sink) = self.sink {
            sink.set_volume(vol.clamp(0.0, 1.0));
        }
    }

    fn new_sink(&self) -> Result<Sink> {
        let sink = Sink::try_new(&self.stream_handle).context("Failed to create audio sink")?;
        sink.set_volume(self.volume());
        Ok(sink)
    }

    /// Play a single WAV buffer.
    pub fn play_bytes(&mut self, wav_bytes: &[u8]) -> Result<()> {
        self.play_sequence(&[wav_bytes.to_vec()])
    }

    /// Play a sequence of WAV buffers seamlessly concatenated.
    pub fn play_sequence(&mut self, chunks: &[Vec<u8>]) -> Result<()> {
        self.stop_inner();
        if chunks.is_empty() {
            return Ok(());
        }

        let sink = self.new_sink()?;
        for chunk in chunks {
            let cursor = std::io::Cursor::new(chunk.clone());
            match Decoder::new_wav(cursor) {
                Ok(src) => sink.append(src),
                Err(e) => eprintln!("Warning: skipping bad audio chunk: {}", e),
            }
        }

        self.sink = Some(sink);
        self.state.store(
            encode_state(PlaybackState::Playing),
            std::sync::atomic::Ordering::Release,
        );
        Ok(())
    }

    /// Pause playback.
    pub fn pause(&self) {
        if let Some(ref sink) = self.sink {
            sink.pause();
            self.state.store(
                encode_state(PlaybackState::Paused),
                std::sync::atomic::Ordering::Release,
            );
        }
    }

    /// Resume playback.
    pub fn resume(&self) {
        if let Some(ref sink) = self.sink {
            sink.play();
            self.state.store(
                encode_state(PlaybackState::Playing),
                std::sync::atomic::Ordering::Release,
            );
        }
    }

    /// Stop playback and clear the sink.
    pub fn stop(&mut self) {
        self.stop_inner();
    }

    fn stop_inner(&mut self) {
        if let Some(sink) = self.sink.take() {
            sink.stop();
        }
        self.state.store(
            encode_state(PlaybackState::Stopped),
            std::sync::atomic::Ordering::Release,
        );
    }

    /// Check if playback has finished naturally.
    pub fn update_state(&mut self) {
        if let Some(ref sink) = self.sink {
            if sink.empty() && self.state() == PlaybackState::Playing {
                self.state.store(
                    encode_state(PlaybackState::Stopped),
                    std::sync::atomic::Ordering::Release,
                );
                let _ = self.sink.take();
            }
        }
    }
}
