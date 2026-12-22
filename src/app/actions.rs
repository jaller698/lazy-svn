//! Running one change at a time in the background.

use super::App;
use crate::jobs::{Apply, Message, Slot};
use crate::svn::Svn;
use crate::types::ActiveWindow;

impl App {
    /// Whether an action is still running. If so, tell the user to wait.
    pub fn is_busy(&mut self) -> bool {
        let busy = self.jobs.is_running(Slot::Action);
        if busy {
            self.show_error("Wait until the current action has finished");
        }
        busy
    }

    /// Run something that changes files or the server, one at a time.
    /// `label` tells the user what is going on. Check `is_busy` first.
    pub fn start_action(&mut self, label: &str, work: impl FnOnce(&Svn) -> Apply + Send + 'static) {
        self.jobs.start(Slot::Action, label, &self.svn, work);
    }

    /// Ask the user to confirm `svn cleanup`.
    pub fn ask_to_clean_up(&mut self) {
        self.open_popup(ActiveWindow::ConfirmCleanUp);
    }

    /// Called when the user confirms the prompt (presses 'y').
    pub fn confirm_clean_up(&mut self) {
        self.close_popup();
        if self.is_busy() {
            return;
        }
        self.start_action("Cleaning up", |svn| {
            let result = svn.clean_up();
            Box::new(move |app| {
                match result {
                    Ok(_) => app.show_info("Cleaned up the working copy"),
                    Err(e) => app.show_error(e),
                }
                app.refresh_all();
            })
        });
    }

    /// Take in the outcome of a background job. Input is handled elsewhere.
    pub fn finish_job(&mut self, message: Message) {
        if let Message::Finished { slot, id, apply } = message {
            if self.jobs.finish(slot, id) {
                apply(self);
            }
        }
    }

    /// Ask to quit. Returns true if the app can close now. While an action is
    /// running, only a second request closes it.
    pub fn request_quit(&mut self) -> bool {
        if self.jobs.is_running(Slot::Editor) && !self.quit_confirmed {
            self.quit_confirmed = true;
            self.show_error("Your commit message is still open in Neovim. Press q again to quit");
            return false;
        }
        if self.quit_when_done || !self.jobs.is_running(Slot::Action) {
            return true;
        }
        self.quit_when_done = true;
        self.show_info("Closing when this is done. Press q again to close right away");
        false
    }

    /// Wait for all background jobs, including the ones they start.
    #[cfg(test)]
    pub fn settle(&mut self) {
        while self.jobs.any_running() {
            let message = self.jobs.next(std::time::Duration::from_secs(20));
            self.finish_job(message.expect("a background job got stuck"));
        }
    }
}
