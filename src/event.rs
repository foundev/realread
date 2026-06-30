/// Event handling — unified function-key and ctrl-key shortcuts.
use crate::app::{App, FocusMode};
use anyhow::Result;
use crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};
use tokio::sync::mpsc;

pub enum AppEvent {
    Terminal(Event),
}

pub fn start_event_reader() -> Result<mpsc::Receiver<AppEvent>> {
    let (tx, rx) = mpsc::channel::<AppEvent>(256);
    std::thread::spawn(move || {
        loop {
            match crossterm::event::read() {
                Ok(event) => {
                    if tx.blocking_send(AppEvent::Terminal(event)).is_err() {
                        break;
                    }
                }
                Err(e) => {
                    eprintln!("Event read error: {}", e);
                    break;
                }
            }
        }
    });
    Ok(rx)
}

pub fn handle_key_event(app: &mut App, key: KeyEvent) -> bool {
    // ── Voice menu mode ──

    if app.focus == FocusMode::VoiceMenu {
        match key.code {
            KeyCode::Esc => {
                app.focus = FocusMode::Normal;
                app.voice_menu_search.clear();
            }
            KeyCode::Up | KeyCode::Char('k') if !is_modified(key) => app.voice_menu_up(),
            KeyCode::Down | KeyCode::Char('j') if !is_modified(key) => app.voice_menu_down(),
            KeyCode::Enter if !is_modified(key) => {
                app.voice_menu_confirm();
                return true;
            }
            KeyCode::Char(ch) if !is_modified(key) => {
                app.voice_menu_search.push(ch);
                app.voice_menu_offset = 0;
            }
            KeyCode::Backspace => {
                app.voice_menu_search.pop();
                app.voice_menu_offset = 0;
            }
            _ => {}
        }
        return false;
    }

    // ── Core actions ──

    // Quit: F10 or Ctrl-Q or Ctrl-C
    if key.code == KeyCode::F(10)
        || key.code == KeyCode::Char('c')
            && key.modifiers.contains(KeyModifiers::CONTROL)
            && !key
                .modifiers
                .intersects(KeyModifiers::ALT | KeyModifiers::SUPER)
        || key.code == KeyCode::Char('q')
            && key.modifiers.contains(KeyModifiers::CONTROL)
            && !key
                .modifiers
                .intersects(KeyModifiers::ALT | KeyModifiers::SUPER)
    {
        app.should_quit = true;
        return false;
    }

    // Speak: F1 or Ctrl-Enter or Ctrl-Space
    if key.code == KeyCode::F(1)
        || key.code == KeyCode::Enter
            && key.modifiers.contains(KeyModifiers::CONTROL)
            && !key
                .modifiers
                .intersects(KeyModifiers::ALT | KeyModifiers::SUPER)
        || key.code == KeyCode::Char(' ')
            && key.modifiers.contains(KeyModifiers::CONTROL)
            && !key
                .modifiers
                .intersects(KeyModifiers::ALT | KeyModifiers::SUPER)
    {
        if !app.text.trim().is_empty() {
            app.generate_speech();
            return true;
        }
    }

    // Play/Pause: F2 or Ctrl-P
    if key.code == KeyCode::F(2)
        || key.code == KeyCode::Char('p')
            && key.modifiers.contains(KeyModifiers::CONTROL)
            && !key
                .modifiers
                .intersects(KeyModifiers::ALT | KeyModifiers::SUPER)
    {
        app.toggle_play_pause();
    }

    // Stop: F3 or Ctrl-S
    if key.code == KeyCode::F(3)
        || key.code == KeyCode::Char('s')
            && key.modifiers.contains(KeyModifiers::CONTROL)
            && !key
                .modifiers
                .intersects(KeyModifiers::ALT | KeyModifiers::SUPER)
    {
        app.stop_playback();
    }

    // Voice menu: F4 or Ctrl-V
    if key.code == KeyCode::F(4)
        || key.code == KeyCode::Char('v')
            && key.modifiers.contains(KeyModifiers::CONTROL)
            && !key
                .modifiers
                .intersects(KeyModifiers::ALT | KeyModifiers::SUPER)
    {
        app.focus = FocusMode::VoiceMenu;
        app.voice_menu_search.clear();
        app.voice_menu_offset = 0;
        if let Some(idx) = app
            .filtered_voices()
            .iter()
            .position(|v| v.name == app.settings.voice_name)
        {
            app.voice_menu_offset = idx;
        }
        return false;
    }

    // Vol down: F5 or Ctrl+[
    if key.code == KeyCode::F(5)
        || key.code == KeyCode::Char('[')
            && key.modifiers.contains(KeyModifiers::CONTROL)
            && !key
                .modifiers
                .intersects(KeyModifiers::ALT | KeyModifiers::SUPER)
    {
        app.volume_down();
    }

    // Vol up: F6 or Ctrl+]
    if key.code == KeyCode::F(6)
        || key.code == KeyCode::Char(']')
            && key.modifiers.contains(KeyModifiers::CONTROL)
            && !key
                .modifiers
                .intersects(KeyModifiers::ALT | KeyModifiers::SUPER)
    {
        app.volume_up();
    }

    // Speed down: F7 or Ctrl+-
    if key.code == KeyCode::F(7)
        || key.code == KeyCode::Char('-')
            && key.modifiers.contains(KeyModifiers::CONTROL)
            && !key
                .modifiers
                .intersects(KeyModifiers::ALT | KeyModifiers::SUPER)
    {
        app.speed_down();
    }

    // Speed up: F8 or Ctrl+=
    if key.code == KeyCode::F(8)
        || key.code == KeyCode::Char('=')
            && key.modifiers.contains(KeyModifiers::CONTROL)
            && !key
                .modifiers
                .intersects(KeyModifiers::ALT | KeyModifiers::SUPER)
    {
        app.speed_up();
    }

    // ── Text input — normal mode ──

    match key.code {
        KeyCode::Char(ch) if !is_modified(key) => {
            app.append_text(&ch.to_string());
        }
        KeyCode::Enter if !is_modified(key) => {
            app.append_text("\n");
        }
        KeyCode::Backspace => {
            app.text.pop();
            app.text_dirty = true;
        }
        _ => {}
    }

    false
}

fn is_modified(key: KeyEvent) -> bool {
    key.modifiers.contains(KeyModifiers::CONTROL)
        || key.modifiers.contains(KeyModifiers::ALT)
        || key.modifiers.contains(KeyModifiers::SUPER)
}
