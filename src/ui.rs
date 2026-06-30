/// Terminal UI rendering with ratatui — local Piper TTS edition.
use ratatui::{
    Frame,
    layout::{Constraint, Direction, Layout},
    style::{Color, Style, Stylize},
    text::{Line, Span, Text},
    widgets::{Block, BorderType, Borders, Paragraph, Wrap},
};

use crate::app::{App, FocusMode, GeneratorState};
use crate::player::PlaybackState;

pub fn render(frame: &mut Frame, app: &mut App) {
    let area = frame.area();

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Min(3),
            Constraint::Length(6),
            Constraint::Length(1),
        ])
        .split(area);

    match app.focus {
        FocusMode::VoiceMenu => render_voice_menu(frame, area, app),
        FocusMode::Normal => {
            render_text_area(frame, chunks[0], app);
            render_controls(frame, chunks[1], app);
            render_status_bar(frame, chunks[2], app);
        }
    }
}

// ── voice menu ───────────────────────────────────────────────────────────

fn render_voice_menu(frame: &mut Frame, area: ratatui::layout::Rect, app: &App) {
    let voices = app.filtered_voices();
    let lang = app
        .detected_language
        .as_ref()
        .map(|l| format!("{} ({})", l.name, l.code))
        .unwrap_or_else(|| "English".into());
    let q = if app.voice_menu_search.is_empty() {
        "(type to filter)".into()
    } else {
        format!("\"{}\"", app.voice_menu_search)
    };
    let title = format!(" 🎤 Voice Select — {lang} {q} ");

    let block = Block::default()
        .title(title)
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(Color::Magenta));

    let visible = area.height.saturating_sub(6) as usize;
    let n = voices.len();
    let start = app
        .voice_menu_offset
        .saturating_sub(visible / 2)
        .min(n.saturating_sub(visible));
    let end = (start + visible).min(n);

    let mut lines: Vec<Line> = vec![];

    // download progress shown inside menu too
    if app.generator_state == GeneratorState::Downloading {
        let dl = crate::tts::DL_PROGRESS.lock().unwrap();
        if let Some(ref p) = *dl {
            let pct = if p.bytes_total > 0 {
                (p.bytes_done as f64 / p.bytes_total as f64) * 100.0
            } else {
                0.0
            };
            let w: usize = 30;
            let f = (pct / 100.0 * w as f64) as usize;
            let bar = "█".repeat(f) + &"░".repeat(w.saturating_sub(f));
            lines.push(Line::from(Span::styled(
                format!(" ⬇ {}  [{bar}] {pct:.0}%", p.label),
                Style::default().fg(Color::Yellow).bold(),
            )));
            lines.push(Line::from(""));
        }
        drop(dl);
    }

    if n == 0 {
        lines.push(Line::from(Span::styled(
            "No voices for this language yet — type text first.",
            Style::default().fg(Color::DarkGray).italic(),
        )));
    }

    for (i, v) in voices.iter().enumerate().skip(start).take(end - start) {
        let sel = i == app.voice_menu_offset;
        let prefix = if sel { "▶" } else { " " };
        let mark = if v.downloaded { "✓" } else { "⬇" };
        let sty = if sel {
            Style::default().fg(Color::Green).bold()
        } else if v.downloaded {
            Style::default().fg(Color::White)
        } else {
            Style::default().fg(Color::DarkGray)
        };
        lines.push(Line::from(vec![
            Span::styled(format!("{prefix} {mark} "), sty),
            Span::styled(format!("{:55}", v.name), sty),
            Span::styled(
                format!("{:8}", v.quality),
                match v.quality.as_str() {
                    "high" => Style::default().fg(Color::Yellow),
                    "medium" => Style::default().fg(Color::Cyan),
                    _ => Style::default().fg(Color::DarkGray),
                },
            ),
        ]));
    }

    let hint = if n > visible {
        format!(
            "{}/{}  ↑↓ navigate  type to filter  Enter=select  Esc=back",
            app.voice_menu_offset, n
        )
    } else {
        "↑↓ navigate  type to filter  Enter=select  Esc=back".into()
    };
    lines.push(Line::from(Span::styled(
        hint,
        Style::default().fg(Color::DarkGray),
    )));

    frame.render_widget(
        Paragraph::new(Text::from(lines))
            .block(block)
            .scroll((0, 0)),
        area,
    );
}

// ── text area ────────────────────────────────────────────────────────────

fn render_text_area(frame: &mut Frame, area: ratatui::layout::Rect, app: &App) {
    let lang = app
        .detected_language
        .as_ref()
        .map(|l| format!(" {} ({:.0}%) ", l.name, l.confidence * 100.0))
        .unwrap_or_default();

    let block = Block::default()
        .title(" 📝 RealRead ")
        .title_bottom(format!(
            " {} chars · {} words · {}lang{} ",
            app.char_count,
            app.word_count,
            lang,
            if app.text.is_empty() {
                "  [type or paste text, Ctrl-Enter to speak]"
            } else {
                "  [Ctrl-Enter to speak]"
            },
        ))
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(Color::Green));

    let text = if app.text.is_empty() {
        Text::from(vec![Line::from(vec![Span::styled(
            "Paste or type text here, then press Ctrl-Enter to read aloud.",
            Style::default().fg(Color::DarkGray).italic(),
        )])])
    } else {
        Text::from(app.text.clone())
    };

    frame.render_widget(
        Paragraph::new(text)
            .block(block)
            .wrap(Wrap { trim: false })
            .scroll((0, 0)),
        area,
    );
}

// ── controls bar ─────────────────────────────────────────────────────────

fn render_controls(frame: &mut Frame, area: ratatui::layout::Rect, app: &App) {
    let cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Length(36),
            Constraint::Length(18),
            Constraint::Length(16),
            Constraint::Min(10),
        ])
        .margin(1)
        .split(area);

    // ─ column 0: state + progress ─

    let (sym, label) = match app.player.state() {
        PlaybackState::Playing => ("▶", "Playing"),
        PlaybackState::Paused => ("⏸", "Paused"),
        PlaybackState::Stopped => ("⏹", "Stopped"),
        PlaybackState::Generating => ("⏳", "Generating…"),
    };

    let mut parts: Vec<Span> = vec![Span::styled(
        format!("{sym} {label}"),
        Style::default().bold(),
    )];

    // download progress bar (embedded in control bar)
    let dl = crate::tts::DL_PROGRESS.lock().unwrap();
    if let Some(ref p) = *dl {
        let pct = if p.bytes_total > 0 {
            (p.bytes_done as f64 / p.bytes_total as f64) * 100.0
        } else {
            0.0
        };
        let w = 10usize;
        let f = (pct / 100.0 * w as f64) as usize;
        let bar = "█".repeat(f) + &"░".repeat(w.saturating_sub(f));
        parts.push(Span::styled(
            format!("  ⬇[{bar}] {pct:.0}%"),
            Style::default().fg(Color::Yellow),
        ));
    }
    drop(dl);

    match &app.generator_state {
        GeneratorState::Downloading => parts.push(Span::styled(
            " downloading…",
            Style::default().fg(Color::Cyan),
        )),
        GeneratorState::Generating => parts.push(Span::styled(
            " synthesizing…",
            Style::default().fg(Color::Cyan),
        )),
        GeneratorState::Done => parts.push(Span::styled(" ✓", Style::default().fg(Color::Green))),
        GeneratorState::Error(e) => parts.push(Span::styled(
            format!(" ⚠ {e}"),
            Style::default().fg(Color::Red),
        )),
        _ => {}
    }

    frame.render_widget(Paragraph::new(Line::from(parts)), cols[0]);

    // column 1: voice
    frame.render_widget(
        Paragraph::new(Line::from(vec![
            Span::styled("Voice: ", Style::default().fg(Color::Gray)),
            Span::styled(
                app.current_voice_label(),
                Style::default().fg(Color::Magenta).bold(),
            ),
        ])),
        cols[1],
    );

    // column 2: vol + speed
    let v = app.player.volume();
    let s = app.settings.speed;
    frame.render_widget(
        Paragraph::new(Line::from(vec![
            Span::styled(format!("Vol:{v:.0}% "), Style::default().fg(Color::Yellow)),
            Span::styled(format!("Spd:{s:.1}x"), Style::default().fg(Color::Cyan)),
        ])),
        cols[2],
    );

    // column 3: key hints
    frame.render_widget(
        Paragraph::new(Span::styled(
            "[F1]▶ [F2]⏯ [F3]⏹ [F4]voice [F5/F6]vol [F7/F8]spd [F10]quit",
            Style::default().fg(Color::DarkGray),
        )),
        cols[3],
    );
}

// ── status ───────────────────────────────────────────────────────────────

fn render_status_bar(frame: &mut Frame, area: ratatui::layout::Rect, app: &App) {
    let msg = app.status_message.as_deref().unwrap_or("");
    frame.render_widget(
        Paragraph::new(Span::styled(
            msg,
            Style::default().fg(Color::White).bg(Color::Black),
        )),
        area,
    );
}
