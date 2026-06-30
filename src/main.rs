use std::io::stdout;
use std::time::Duration;

use anyhow::Result;
use crossterm::ExecutableCommand;
use crossterm::event::{DisableBracketedPaste, EnableBracketedPaste, Event, KeyEventKind};
use crossterm::terminal::{
    EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode,
};
use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;
use tokio::sync::mpsc;

mod app;
mod config;
mod event;
mod lang;
mod player;
mod tts;
mod ui;

use app::App;
use config::Settings;

#[tokio::main]
async fn main() -> Result<()> {
    let mut settings = Settings::from_env()?;
    tts::ensure_piper()?;

    let available_voices = tts::catalog().to_vec();
    settings.set_voice_for_language("eng", &available_voices);

    enable_raw_mode()?;
    stdout().execute(EnterAlternateScreen)?;
    stdout().execute(EnableBracketedPaste)?;
    let mut terminal = Terminal::new(CrosstermBackend::new(stdout()))?;
    terminal.clear()?;

    let mut app = App::new(settings, available_voices);
    let mut event_rx = event::start_event_reader()?;

    let (tick_tx, mut tick_rx) = mpsc::channel::<()>(1);
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_millis(200)).await;
            if tick_tx.send(()).await.is_err() {
                break;
            }
        }
    });

    loop {
        if app.should_quit {
            break;
        }

        // Process at most one event and one tick per iteration, so we
        // always redraw — crucial for showing download progress.
        tokio::select! {
            Some(ev) = event_rx.recv() => {
                handle_event(&mut app, ev);
            }
            Some(()) = tick_rx.recv() => {
                app.tick();
            }
            else => break,
        }

        if app.should_quit {
            break;
        }

        terminal.draw(|frame| ui::render(frame, &mut app))?;
    }

    app.player.stop();
    disable_raw_mode()?;
    stdout().execute(DisableBracketedPaste)?;
    stdout().execute(LeaveAlternateScreen)?;
    terminal.show_cursor()?;

    println!("Goodbye!");
    Ok(())
}

fn handle_event(app: &mut App, ev: event::AppEvent) {
    let event::AppEvent::Terminal(terminal_event) = ev;
    match terminal_event {
        Event::Key(key) => {
            if key.kind != KeyEventKind::Press {
                return;
            }
            event::handle_key_event(app, key);
        }
        Event::Paste(content) => {
            app.append_text(&content);
        }
        Event::Resize(_cols, _rows) => {}
        _ => {}
    }
}
