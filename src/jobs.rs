//! Running work in background threads, so that the app never waits for SVN.
//!
//! A job runs off the main thread and hands back a closure. The main loop then
//! runs that closure on the `App`, so only one thread ever changes the state.

use crate::app::App;
use crate::svn::{Cancel, Svn};
use crossterm::event::Event;
use std::collections::HashMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::thread;
use std::time::{Duration, Instant};

/// What to do with the outcome of a job.
pub type Apply = Box<dyn FnOnce(&mut App) + Send>;

/// Each slot holds one job at a time.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Slot {
    /// Something that changes files or the server. Never replaced or stopped.
    Action,
    /// The others only read. A new job replaces the one that is running.
    Status,
    Branches,
    Log,
    Diff,
    RevisionFiles,
    Neovim,
    /// Waiting for the commit message that is open in Neovim.
    Editor,
}

/// Everything the main loop reacts to.
pub enum Message {
    Input(Event),
    Finished { slot: Slot, id: u64, apply: Apply },
}

struct Job {
    id: u64,
    /// Shown while the job runs. Empty for work the user did not ask for.
    label: String,
    started: Instant,
    cancel: Cancel,
}

pub struct Jobs {
    sender: Sender<Message>,
    receiver: Receiver<Message>,
    running: HashMap<Slot, Job>,
    last_id: u64,
}

impl Jobs {
    pub fn new() -> Jobs {
        let (sender, receiver) = channel();
        Jobs {
            sender,
            receiver,
            running: HashMap::new(),
            last_id: 0,
        }
    }

    /// Where to send input events for the main loop.
    pub fn sender(&self) -> Sender<Message> {
        self.sender.clone()
    }

    /// Run `work` in the background, replacing the job in the same slot.
    pub fn start(
        &mut self,
        slot: Slot,
        label: &str,
        svn: &Svn,
        work: impl FnOnce(&Svn) -> Apply + Send + 'static,
    ) {
        self.cancel(slot);
        self.last_id += 1;
        let id = self.last_id;
        let cancel = Cancel::default();
        let svn = svn.with_cancel(cancel.clone());
        self.running.insert(
            slot,
            Job {
                id,
                label: label.to_string(),
                started: Instant::now(),
                cancel,
            },
        );
        let sender = self.sender.clone();
        thread::spawn(move || {
            // Without an answer the slot would stay busy forever.
            let apply = catch_unwind(AssertUnwindSafe(|| work(&svn))).unwrap_or_else(|_| {
                Box::new(|app: &mut App| app.show_error("Internal error, see the log file"))
            });
            // This fails only when the app is closing.
            let _ = sender.send(Message::Finished { slot, id, apply });
        });
    }

    /// Stop the job in `slot`, if any. Its outcome will be ignored.
    pub fn cancel(&mut self, slot: Slot) {
        if let Some(job) = self.running.remove(&slot) {
            job.cancel.cancel();
        }
    }

    /// Mark a job as done. Returns false if it was replaced in the meantime.
    pub fn finish(&mut self, slot: Slot, id: u64) -> bool {
        let is_current = self.running.get(&slot).is_some_and(|job| job.id == id);
        if is_current {
            self.running.remove(&slot);
        }
        is_current
    }

    pub fn is_running(&self, slot: Slot) -> bool {
        self.running.contains_key(&slot)
    }

    /// What to show as in progress: the action, or else the oldest job that
    /// has been running long enough to notice.
    pub fn busy_label(&self) -> Option<&str> {
        if let Some(action) = self.running.get(&Slot::Action) {
            return Some(&action.label);
        }
        self.running
            .values()
            .filter(|job| !job.label.is_empty())
            .filter(|job| job.started.elapsed() > Duration::from_millis(150))
            .min_by_key(|job| job.started)
            .map(|job| job.label.as_str())
    }

    /// Whether the screen has to be redrawn regularly for the progress display.
    pub fn has_visible_job(&self) -> bool {
        self.running.values().any(|job| !job.label.is_empty())
    }

    /// Wait up to `timeout` for the next message.
    pub fn next(&self, timeout: Duration) -> Option<Message> {
        match self.receiver.recv_timeout(timeout) {
            Ok(message) => Some(message),
            // `self` holds a sender, so the channel can't be disconnected.
            Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => None,
        }
    }

    #[cfg(test)]
    pub fn any_running(&self) -> bool {
        !self.running.is_empty()
    }
}
