mod app;
mod export;
mod input;
mod jobs;
mod keys;
mod paths;
mod svn;
mod types;
mod ui;

use crossterm::{
    event::{self, DisableMouseCapture, EnableMouseCapture, Event, KeyEventKind},
    execute,
    terminal::{EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode},
};
use log::LevelFilter;
use ratatui::{
    Terminal,
    backend::{Backend, CrosstermBackend},
};
use simplelog::{CombinedLogger, Config, WriteLogger};
use std::{error::Error, fs, io, thread, time::Duration};

use app::App;
use input::{Flow, handle_key, handle_mouse};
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
        let _ = disable_raw_mode();
        let _ = execute!(
            io::stdout(),
            LeaveAlternateScreen,
            DisableMouseCapture,
            crossterm::cursor::Show
        );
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
    enable_raw_mode()?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen, EnableMouseCapture)?;
    let mut terminal = Terminal::new(CrosstermBackend::new(stdout))?;

    let mut app = App::new();
    let res = run_loop(&mut terminal, &mut app);

    disable_raw_mode()?;
    execute!(
        terminal.backend_mut(),
        LeaveAlternateScreen,
        DisableMouseCapture
    )?;
    terminal.show_cursor()?;

    if let Err(e) = res {
        log::error!("Fatal error: {e}");
        println!("Error: {}", e);
    }
    log::info!("lazy-svn exiting");
    Ok(())
}

/// Pass on terminal events. Reading them blocks, so it gets its own thread.
fn read_input(app: &App) {
    let sender = app.jobs.sender();
    thread::spawn(move || {
        while let Ok(event) = event::read() {
            if sender.send(Message::Input(event)).is_err() {
                break;
            }
        }
    });
}

fn run_loop<B: Backend>(terminal: &mut Terminal<B>, app: &mut App) -> io::Result<()> {
    read_input(app);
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
        _ => Flow::Continue,
    }
}
