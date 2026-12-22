mod app;
mod input;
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
use std::{error::Error, fs, io};

use app::App;
use input::{Flow, handle_key};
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
    std::panic::set_hook(Box::new(move |info| {
        log::error!("{info}");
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

fn run_loop<B: Backend>(terminal: &mut Terminal<B>, app: &mut App) -> io::Result<()> {
    loop {
        if terminal.draw(|f| ui(f, app)).is_err() {
            log::error!("Error drawing UI");
            return io::Result::Err(io::Error::new(io::ErrorKind::Other, "Failed to draw UI"));
        }
        if let Event::Key(key) = event::read()? {
            if key.kind == KeyEventKind::Press && handle_key(app, key) == Flow::Quit {
                return Ok(());
            }
        }
    }
}
