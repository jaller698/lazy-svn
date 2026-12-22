//! The Branches panel: listing branches and switching between them.
//!
//! This relies on the usual repository layout, with `trunk` and `branches`
//! next to each other in the project folder.

use super::App;
use super::conflicts::conflict_notice;
use crate::jobs::Slot;
use crate::svn::{self, Svn};
use crate::types::{ActiveWindow, Branch};
use log::{debug, info};

/// Where a working copy sits in the usual trunk and branches layout.
#[derive(Debug, PartialEq)]
struct Layout {
    /// The folder that holds `trunk` and `branches`.
    project_url: String,
    /// The rest of the URL when only part of a branch is checked out, starting
    /// with a slash. Otherwise empty.
    subfolder: String,
}

fn parse_layout(url: &str, repository_root: &str) -> Option<Layout> {
    let path = url.strip_prefix(repository_root)?;
    let parts: Vec<&str> = path.split('/').skip(1).collect();
    let i = parts
        .iter()
        .position(|p| matches!(*p, "trunk" | "branches" | "tags"))?;
    let branch_len = if parts[i] == "trunk" { 1 } else { 2 };
    let subfolder = parts.get(i + branch_len..)?;
    let join = |parts: &[&str]| parts.iter().map(|p| format!("/{p}")).collect::<String>();
    Some(Layout {
        project_url: format!("{repository_root}{}", join(&parts[..i])),
        subfolder: join(subfolder),
    })
}

fn load_branches(svn: &Svn) -> Result<Vec<Branch>, String> {
    let info = svn.root_info()?;
    let field = |key| svn::parse_info_field(&info, key).ok_or("No working copy URL found");
    let url = field("URL")?;
    let layout = parse_layout(&url, &field("Repository Root")?)
        .ok_or("This working copy is not in a trunk or branches folder")?;

    let branch = |name: String, folder: String| {
        let branch_url = format!("{}/{folder}{}", layout.project_url, layout.subfolder);
        Branch {
            name,
            is_current: branch_url == url,
            url: branch_url,
        }
    };
    let folders = svn::parse_folders(&svn.list(&layout.project_url)?);
    let has = |name: &str| folders.iter().any(|f| f == name);
    let mut branches = Vec::new();
    if has("trunk") {
        branches.push(branch("trunk".into(), "trunk".into()));
    }
    if has("branches") {
        let output = svn.list(&format!("{}/branches", layout.project_url))?;
        for name in svn::parse_folders(&output) {
            let folder = format!("branches/{}", svn::url_encode(&name));
            branches.push(branch(name, folder));
        }
    }
    Ok(branches)
}

impl App {
    pub fn refresh_branches(&mut self) {
        debug!("Refreshing branch list");
        let label = "Loading branches";
        self.jobs.start(Slot::Branches, label, &self.svn, |svn| {
            let result = load_branches(svn);
            Box::new(move |app| app.show_branches(result))
        });
    }

    fn show_branches(&mut self, result: Result<Vec<Branch>, String>) {
        let selected = self
            .branch_list_state
            .selected()
            .and_then(|i| self.branch_list.get(i))
            .map(|b| b.name.clone());
        self.branch_error = None;
        match result {
            Ok(branches) => self.branch_list = branches,
            Err(e) => {
                self.branch_list = Vec::new();
                self.branch_error = e.lines().next().map(str::to_string);
            }
        }
        info!("Branch list: {} branch(es) loaded", self.branch_list.len());

        // Stay on the same branch, or start on the current one.
        let position =
            |matches: &dyn Fn(&Branch) -> bool| self.branch_list.iter().position(matches);
        let cursor = position(&|b| Some(&b.name) == selected.as_ref())
            .or_else(|| position(&|b| b.is_current))
            .or_else(|| position(&|_| true));
        self.branch_list_state.select(cursor);
    }

    /// Ask the user to confirm switching to the selected branch.
    pub fn switch_to_selected_branch(&mut self) {
        let selected = self.branch_list_state.selected();
        let Some(branch) = selected.and_then(|i| self.branch_list.get(i)) else {
            return;
        };
        if branch.is_current {
            self.show_info(format!("You are already on {}", branch.name));
            return;
        }
        self.switch_target = Some(branch.clone());
        self.active_window = ActiveWindow::ConfirmSwitch;
    }

    /// Called when the user confirms the switch (presses 'y').
    pub fn confirm_switch(&mut self) {
        self.active_window = ActiveWindow::Branches;
        let Some(branch) = self.switch_target.take() else {
            return;
        };
        if self.is_busy() {
            return;
        }
        info!("Switching to {}", branch.url);
        self.start_action(&format!("Switching to {}", branch.name), move |svn| {
            let result = svn.root_info().and_then(|info| {
                let root = svn::parse_info_field(&info, "Working Copy Root Path")
                    .ok_or("No working copy root found")?;
                svn.switch(&branch.url, &root)
            });
            Box::new(move |app| {
                match result {
                    Ok(output) => {
                        // The log belongs to the old branch. Start again at the top.
                        app.revision_list_state.select(None);
                        app.log_from = None;
                        app.history = None;
                        app.revision_files_of = None;
                        if svn::has_conflicts(&output) {
                            let what = format!("Switched to {}", branch.name);
                            app.show_error(conflict_notice(&what));
                        } else {
                            app.show_info(format!("Switched to {}", branch.name));
                        }
                    }
                    Err(e) => app.show_error(e),
                }
                app.refresh_all();
            })
        });
    }

    pub fn next_branch(&mut self) {
        let i = match self.branch_list_state.selected() {
            Some(i) => {
                if i >= self.branch_list.len().saturating_sub(1) {
                    0
                } else {
                    i + 1
                }
            }
            None => 0,
        };
        self.branch_list_state.select(Some(i));
    }

    pub fn previous_branch(&mut self) {
        let i = match self.branch_list_state.selected() {
            Some(i) => {
                if i == 0 {
                    self.branch_list.len().saturating_sub(1)
                } else {
                    i - 1
                }
            }
            None => 0,
        };
        self.branch_list_state.select(Some(i));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn branch(name: &str) -> Branch {
        Branch {
            name: name.to_string(),
            url: format!("file:///repo/branches/{name}"),
            is_current: false,
        }
    }

    fn layout(url: &str) -> Option<(String, String)> {
        parse_layout(url, "file:///repo").map(|l| (l.project_url, l.subfolder))
    }

    #[test]
    fn test_parse_layout() {
        let expect = |project: &str, sub: &str| Some((project.to_string(), sub.to_string()));
        assert_eq!(layout("file:///repo/trunk"), expect("file:///repo", ""));
        assert_eq!(
            layout("file:///repo/branches/feat"),
            expect("file:///repo", "")
        );
        assert_eq!(
            layout("file:///repo/my-trunk/trunk/src/lib"),
            expect("file:///repo/my-trunk", "/src/lib")
        );
        assert_eq!(
            layout("file:///repo/app/branches/feat/src"),
            expect("file:///repo/app", "/src")
        );
        assert_eq!(layout("file:///repo"), None);
        assert_eq!(layout("file:///repo/branches"), None);
        assert_eq!(layout("file:///repo/other"), None);
    }

    #[test]
    fn test_next_branch_advances_selection() {
        let mut app = App::test_new();
        app.branch_list = vec![branch("main"), branch("dev"), branch("feature")];
        app.branch_list_state.select(Some(0));

        app.next_branch();
        assert_eq!(app.branch_list_state.selected(), Some(1));
        app.next_branch();
        assert_eq!(app.branch_list_state.selected(), Some(2));
    }

    #[test]
    fn test_next_branch_wraps_around() {
        let mut app = App::test_new();
        app.branch_list = vec![branch("a"), branch("b")];
        app.branch_list_state.select(Some(1));

        app.next_branch();
        assert_eq!(app.branch_list_state.selected(), Some(0));
    }

    #[test]
    fn test_previous_branch_retreats_selection() {
        let mut app = App::test_new();
        app.branch_list = vec![branch("main"), branch("dev")];
        app.branch_list_state.select(Some(1));

        app.previous_branch();
        assert_eq!(app.branch_list_state.selected(), Some(0));
    }

    #[test]
    fn test_previous_branch_wraps_around() {
        let mut app = App::test_new();
        app.branch_list = vec![branch("a"), branch("b"), branch("c")];
        app.branch_list_state.select(Some(0));

        app.previous_branch();
        assert_eq!(app.branch_list_state.selected(), Some(2));
    }
}
