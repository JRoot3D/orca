use anyhow::{Context, Result};
use std::io::{Read, Write};
use std::path::Path;
use std::sync::{Arc, Mutex};

use alacritty_terminal::event::{Event, EventListener};
use alacritty_terminal::grid::{Dimensions, Scroll};
use alacritty_terminal::sync::FairMutex;
use alacritty_terminal::term::{Config, Term};
use alacritty_terminal::vte::ansi::{Processor, StdSyncHandler};
use portable_pty::{Child, CommandBuilder, MasterPty, PtySize, native_pty_system};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TerminalSize {
    pub cols: u16,
    pub rows: u16,
}

impl Dimensions for TerminalSize {
    fn total_lines(&self) -> usize {
        self.rows as usize
    }
    fn screen_lines(&self) -> usize {
        self.rows as usize
    }
    fn columns(&self) -> usize {
        self.cols as usize
    }
}

#[derive(Debug, Clone)]
pub enum SessionEvent {
    /// New output was applied to the grid; the view should repaint.
    Wakeup,
    Title(String),
    Bell,
    /// Program asked to put text on the clipboard (OSC 52).
    ClipboardStore(String),
    Exited,
}

type SharedWriter = Arc<Mutex<Box<dyn Write + Send>>>;

#[derive(Clone)]
pub struct Listener {
    events: flume::Sender<SessionEvent>,
    writer: SharedWriter,
}

impl EventListener for Listener {
    fn send_event(&self, event: Event) {
        let mapped = match event {
            // Replies to terminal queries (DA, DSR, ...) must go straight back to the program.
            Event::PtyWrite(text) => {
                let _ = self.writer.lock().map(|mut w| w.write_all(text.as_bytes()));
                return;
            }
            Event::Title(t) => SessionEvent::Title(t),
            Event::ResetTitle => SessionEvent::Title(String::new()),
            Event::Bell => SessionEvent::Bell,
            Event::ClipboardStore(_, text) => SessionEvent::ClipboardStore(text),
            Event::Exit | Event::ChildExit(_) => SessionEvent::Exited,
            _ => return,
        };
        let _ = self.events.send(mapped);
    }
}

pub struct TerminalSession {
    pub term: Arc<FairMutex<Term<Listener>>>,
    writer: SharedWriter,
    master: Box<dyn MasterPty + Send>,
    child: Box<dyn Child + Send + Sync>,
    size: TerminalSize,
}

impl TerminalSession {
    pub fn spawn(shell: &str, cwd: &Path, size: TerminalSize) -> Result<(Self, flume::Receiver<SessionEvent>)> {
        let pty = native_pty_system()
            .openpty(PtySize { rows: size.rows, cols: size.cols, pixel_width: 0, pixel_height: 0 })
            .context("open pty")?;
        let mut cmd = CommandBuilder::new(shell);
        if !cfg!(windows) {
            cmd.arg("-l");
        }
        cmd.cwd(cwd);
        cmd.env("TERM", "xterm-256color");
        cmd.env("COLORTERM", "truecolor");
        cmd.env("TERM_PROGRAM", "Orca");
        let child = pty.slave.spawn_command(cmd).with_context(|| format!("spawn {shell}"))?;
        drop(pty.slave);

        let writer: SharedWriter = Arc::new(Mutex::new(pty.master.take_writer()?));
        let mut reader = pty.master.try_clone_reader()?;
        let (tx, rx) = flume::unbounded();
        let listener = Listener { events: tx.clone(), writer: writer.clone() };
        let term = Arc::new(FairMutex::new(Term::new(Config::default(), &size, listener)));

        let reader_term = term.clone();
        std::thread::Builder::new().name("orca-pty-reader".into()).spawn(move || {
            let mut parser: Processor<StdSyncHandler> = Processor::new();
            let mut buf = vec![0u8; 64 * 1024];
            loop {
                match reader.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        parser.advance(&mut *reader_term.lock(), &buf[..n]);
                        // Coalesce: only signal when the view hasn't been woken yet.
                        if tx.is_empty() {
                            let _ = tx.send(SessionEvent::Wakeup);
                        }
                    }
                }
            }
            let _ = tx.send(SessionEvent::Exited);
        })?;

        Ok((Self { term, writer, master: pty.master, child, size }, rx))
    }

    pub fn write(&self, bytes: &[u8]) {
        if let Ok(mut w) = self.writer.lock() {
            let _ = w.write_all(bytes);
            let _ = w.flush();
        }
    }

    /// Sends text as a bracketed paste when the program enabled it.
    pub fn paste(&self, text: &str) {
        let bracketed = self.term.lock().mode().contains(alacritty_terminal::term::TermMode::BRACKETED_PASTE);
        let text = text.replace("\r\n", "\r").replace('\n', "\r");
        if bracketed {
            self.write(format!("\x1b[200~{}\x1b[201~", text.replace('\x1b', "")).as_bytes());
        } else {
            self.write(text.as_bytes());
        }
    }

    pub fn size(&self) -> TerminalSize {
        self.size
    }

    pub fn resize(&mut self, size: TerminalSize) {
        if size == self.size || size.cols == 0 || size.rows == 0 {
            return;
        }
        self.size = size;
        let _ = self.master.resize(PtySize { rows: size.rows, cols: size.cols, pixel_width: 0, pixel_height: 0 });
        self.term.lock().resize(size);
    }

    pub fn scroll(&self, lines: i32) {
        self.term.lock().scroll_display(Scroll::Delta(lines));
    }

    pub fn scroll_to_bottom(&self) {
        self.term.lock().scroll_display(Scroll::Bottom);
    }

    pub fn is_alive(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }

    /// Plain text of the visible screen, for tests and "copy screen".
    pub fn screen_text(&self) -> String {
        let term = self.term.lock();
        let content = term.renderable_content();
        let cols = term.columns();
        let mut lines: Vec<String> = vec![String::new(); term.screen_lines()];
        for cell in content.display_iter {
            let row = (cell.point.line.0 + content.display_offset as i32) as usize;
            if let Some(line) = lines.get_mut(row) {
                if line.chars().count() < cols {
                    line.push(cell.c);
                }
            }
        }
        lines.iter().map(|l| l.trim_end()).collect::<Vec<_>>().join("\n").trim_end().to_string()
    }
}

impl Drop for TerminalSession {
    fn drop(&mut self) {
        let _ = self.child.kill();
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    fn runs_a_shell_and_renders_its_output() {
        let dir = std::env::temp_dir();
        let (session, rx) = TerminalSession::spawn("/bin/sh", &dir, TerminalSize { cols: 80, rows: 24 }).unwrap();
        session.write(b"printf 'orca-%s\\n' ok\r");
        let deadline = Instant::now() + Duration::from_secs(10);
        while !session.screen_text().contains("orca-ok") {
            assert!(Instant::now() < deadline, "screen was:\n{}", session.screen_text());
            let _ = rx.recv_timeout(Duration::from_millis(100));
        }
    }
}
