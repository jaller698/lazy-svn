mod app;
mod export;
mod input;
mod jobs;
mod keys;
mod paths;
mod svn;
mod text;
mod types;
mod ui;

use crossterm::{
    cursor,
    event::{
        self, DisableBracketedPaste, DisableMouseCapture, EnableBracketedPaste, EnableMouseCapture,
        Event, KeyEventKind,
    },
    execute,
    terminal::{EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode},
};
use log::LevelFilter;
use ratatui::{
    Terminal,
    backend::{Backend, CrosstermBackend},
};
use simplelog::{CombinedLogger, Config, WriteLogger};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::{error::Error, fs, io, thread, time::Duration};

use app::App;
use input::{Flow, handle_key, handle_mouse, handle_paste};
use jobs::{Message, Slot};
use paths::Paths;
use ui::ui;

fn init_logger() -> Result<(), Box<dyn Error>> {
    let log_dir = Paths::from_env().data_dir();
    fs::create_dir_all(&log_dir)?;
    let log_path = log_dir.join("lazy-svn.log");
    let log_file = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&log_path)?;

    let level = if cfg!(debug_assertions) {
        LevelFilter::Debug
    } else {
        LevelFilter::Info
    };

    CombinedLogger::init(vec![WriteLogger::new(level, Config::default(), log_file)])?;
    log::info!("lazy-svn started, log file: {}", log_path.display());
    Ok(())
}

/// Prepare the terminal for drawing, and for reading keys, mouse and pasted text.
fn take_terminal() -> io::Result<()> {
    enable_raw_mode()?;
    execute!(
        io::stdout(),
        EnterAlternateScreen,
        EnableMouseCapture,
        EnableBracketedPaste
    )
}

/// Give the terminal back in the state it was in.
fn release_terminal() -> io::Result<()> {
    disable_raw_mode()?;
    execute!(
        io::stdout(),
        DisableBracketedPaste,
        DisableMouseCapture,
        LeaveAlternateScreen,
        cursor::Show
    )
}

/// Leave the terminal usable, with the message visible, if the app crashes.
fn restore_terminal_on_panic() {
    let default_hook = std::panic::take_hook();
    let main_thread = thread::current().id();
    std::panic::set_hook(Box::new(move |info| {
        log::error!("{info}");
        // The app goes on if a background job crashes.
        if thread::current().id() != main_thread {
            return;
        }
        let _ = release_terminal();
        default_hook(info);
    }));
}

fn main() -> Result<(), Box<dyn Error>> {
    if let Some(result) = export::run_if_called_by_svn() {
        return Ok(result?);
    }
    if let Err(e) = init_logger() {
        eprintln!("Warning: could not initialise logger: {e}");
    }

    restore_terminal_on_panic();
    take_terminal()?;
    let mut terminal = Terminal::new(CrosstermBackend::new(io::stdout()))?;

    let mut app = App::new();
    let res = run_loop(&mut terminal, &mut app);

    release_terminal()?;

    if let Err(e) = res {
        log::error!("Fatal error: {e}");
        println!("Error: {}", e);
    }
    log::info!("lazy-svn exiting");
    Ok(())
}

/// Passes on terminal events from its own thread, because reading them blocks.
/// While an editor uses the terminal, the thread must leave the input alone.
#[derive(Clone, Default)]
struct InputReader {
    paused: Arc<AtomicBool>,
    reading: Arc<Mutex<()>>,
}

impl InputReader {
    fn start(&self, sender: Sender<Message>) {
        let reader = self.clone();
        thread::spawn(move || {
            loop {
                if reader.paused.load(Ordering::SeqCst) {
                    thread::sleep(Duration::from_millis(20));
                    continue;
                }
                let event = {
                    let _reading = reader.lock();
                    if reader.paused.load(Ordering::SeqCst) {
                        continue;
                    }
                    match event::poll(Duration::from_millis(200)) {
                        Ok(true) => event::read(),
                        Ok(false) => continue,
                        Err(e) => Err(e),
                    }
                };
                let Ok(event) = event else { break };
                if sender.send(Message::Input(event)).is_err() {
                    break;
                }
            }
        });
    }

    /// Returns when the thread has stopped reading.
    fn pause(&self) {
        self.paused.store(true, Ordering::SeqCst);
        drop(self.lock());
    }

    fn resume(&self) {
        self.paused.store(false, Ordering::SeqCst);
    }

    fn lock(&self) -> MutexGuard<'_, ()> {
        self.reading.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn run_loop<B: Backend>(terminal: &mut Terminal<B>, app: &mut App) -> io::Result<()> {
    let input = InputReader::default();
    input.start(app.jobs.sender());
    loop {
        if terminal.draw(|f| ui(f, app)).is_err() {
            log::error!("Error drawing UI");
            return Err(io::Error::other("Failed to draw UI"));
        }
        // Wake up for the progress display or, when idle, for auto-refresh.
        let timeout = if app.jobs.has_visible_job() {
            Duration::from_millis(100)
        } else {
            Duration::from_secs(1)
        };
        // Handle everything that is waiting before drawing again.
        let mut next = app.jobs.next(timeout);
        while let Some(message) = next {
            match message {
                Message::Input(event) => {
                    if handle_event(app, event) == Flow::Quit {
                        return Ok(());
                    }
                }
                finished => app.finish_job(finished),
            }
            next = app.jobs.next(Duration::ZERO);
        }
        if app.quit_when_done && !app.jobs.is_running(Slot::Action) {
            return Ok(());
        }
        if let Some(request) = app.editor_request.take() {
            input.pause();
            release_terminal()?;
            app.run_editor(request);
            take_terminal()?;
            input.resume();
            // The editor has drawn over everything.
            if terminal.clear().is_err() {
                return Err(io::Error::other("Failed to clear the screen"));
            }
        }
        app.auto_refresh();
    }
}

fn handle_event(app: &mut App, event: Event) -> Flow {
    match event {
        Event::Key(key) if key.kind == KeyEventKind::Press => handle_key(app, key),
        Event::Mouse(mouse) => {
            handle_mouse(app, mouse);
            Flow::Continue
        }
        Event::Paste(text) => {
            handle_paste(app, &text);
            Flow::Continue
        }
        _ => Flow::Continue,
    }
}
