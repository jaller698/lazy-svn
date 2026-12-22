//! Tests that run the real `svn` against a throwaway repository.

use super::App;
use super::DiffSource;
use crate::paths::Paths;
use crate::svn::Svn;
use crate::types::{ActiveWindow, FileTreeNode};
use std::fs;
use std::path::PathBuf;
use std::process::Command;
use tempfile::TempDir;

struct Sandbox {
    root: TempDir,
}

fn run(program: &str, args: &[&str], dir: PathBuf) -> String {
    let output = Command::new(program)
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap_or_else(|e| panic!("these tests need {program} installed: {e}"));
    assert!(
        output.status.success(),
        "{program} {args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).into_owned()
}

impl Sandbox {
    /// A repository with trunk and branches, and `a.txt` and `dir/b.txt`
    /// committed in a working copy of trunk.
    fn new() -> Sandbox {
        let sandbox = Sandbox {
            root: tempfile::tempdir().unwrap(),
        };
        let root = sandbox.root.path().to_path_buf();
        run("svnadmin", &["create", "repo"], root.clone());
        let trunk = sandbox.url("trunk");
        run(
            "svn",
            &["mkdir", "-m", "init", &trunk, &sandbox.url("branches")],
            root.clone(),
        );
        run("svn", &["checkout", &trunk, "wc"], root);
        sandbox.write("a.txt", "one\ntwo\n");
        fs::create_dir(sandbox.path("dir")).unwrap();
        sandbox.write("dir/b.txt", "b\n");
        sandbox.svn(&["add", "a.txt", "dir"]);
        sandbox.svn(&["commit", "-m", "add files"]);
        sandbox.svn(&["update"]);
        sandbox
    }

    fn url(&self, path: &str) -> String {
        format!("file://{}/repo/{path}", self.root.path().display())
    }

    fn path(&self, path: &str) -> PathBuf {
        self.root.path().join("wc").join(path)
    }

    fn write(&self, path: &str, content: &str) {
        fs::write(self.path(path), content).unwrap();
    }

    fn read(&self, path: &str) -> String {
        fs::read_to_string(self.path(path)).unwrap()
    }

    fn svn(&self, args: &[&str]) -> String {
        run("svn", args, self.path(""))
    }

    /// The output of `svn status`, one entry per line, sorted.
    fn status(&self) -> Vec<String> {
        let mut lines: Vec<String> = self.svn(&["status"]).lines().map(String::from).collect();
        lines.sort();
        lines
    }

    fn open(&self) -> App {
        let svn = Svn::new(self.path(""));
        let mut app = App::open(svn, Paths::in_home(self.root.path().join("home")));
        app.settle();
        app
    }

    fn delete(&self, app: &mut App, targets: &[&str]) {
        app.delete_targets = targets.iter().map(|t| t.to_string()).collect();
        app.confirm_delete();
        app.settle();
    }
}

/// Commit and wait for it. Returns whether it worked.
fn commit(app: &mut App) -> bool {
    app.do_commit();
    app.settle();
    !app.notice.as_ref().is_some_and(|n| n.is_error)
}

fn error(app: &App) -> &str {
    match &app.notice {
        Some(notice) if notice.is_error => &notice.text,
        other => panic!("expected an error, got {other:?}"),
    }
}

fn assert_no_error(app: &App) {
    assert!(
        !app.notice.as_ref().is_some_and(|n| n.is_error),
        "{:?}",
        app.notice
    );
}

#[test]
fn undo_restores_uncommitted_changes() {
    let sandbox = Sandbox::new();
    sandbox.write("a.txt", "edited\n");
    let mut app = sandbox.open();
    sandbox.delete(&mut app, &["a.txt"]);
    assert!(!sandbox.path("a.txt").exists());
    app.undo_last_delete();
    app.settle();
    assert_no_error(&app);
    assert_eq!(sandbox.read("a.txt"), "edited\n");
    assert_eq!(sandbox.status(), ["M       a.txt"]);
}

#[test]
fn undo_restores_an_unversioned_folder() {
    let sandbox = Sandbox::new();
    fs::create_dir_all(sandbox.path("new/deep")).unwrap();
    sandbox.write("new/deep/c.txt", "precious\n");
    let mut app = sandbox.open();
    sandbox.delete(&mut app, &["new"]);
    assert!(!sandbox.path("new").exists());
    app.undo_last_delete();
    app.settle();
    assert_no_error(&app);
    assert_eq!(sandbox.read("new/deep/c.txt"), "precious\n");
    assert_eq!(sandbox.status(), ["?       new"]);
}

#[test]
fn undo_restores_added_files_as_added() {
    let sandbox = Sandbox::new();
    fs::create_dir(sandbox.path("new")).unwrap();
    sandbox.write("new/c.txt", "c\n");
    sandbox.svn(&["add", "new"]);
    sandbox.write("new/unversioned.txt", "u\n");
    let before = sandbox.status();
    let mut app = sandbox.open();
    sandbox.delete(&mut app, &["new"]);
    app.undo_last_delete();
    app.settle();
    assert_no_error(&app);
    assert_eq!(sandbox.read("new/c.txt"), "c\n");
    assert_eq!(sandbox.status(), before);
}

#[test]
fn undo_restores_everything_inside_a_versioned_folder() {
    let sandbox = Sandbox::new();
    sandbox.svn(&["propset", "p", "v", "dir"]);
    sandbox.write("dir/b.txt", "edited\n");
    sandbox.write("dir/loose.txt", "loose\n");
    let mut app = sandbox.open();
    sandbox.delete(&mut app, &["dir"]);
    app.undo_last_delete();
    app.settle();
    assert_no_error(&app);
    assert_eq!(sandbox.read("dir/b.txt"), "edited\n");
    assert_eq!(sandbox.read("dir/loose.txt"), "loose\n");
}

#[test]
fn undo_does_not_overwrite_a_file_created_since() {
    let sandbox = Sandbox::new();
    sandbox.write("n.txt", "old\n");
    let mut app = sandbox.open();
    sandbox.delete(&mut app, &["n.txt"]);
    sandbox.write("n.txt", "new\n");
    app.undo_last_delete();
    app.settle();
    assert!(error(&app).contains("n.txt exists again"));
    assert_eq!(sandbox.read("n.txt"), "new\n");
    // The backup is still there for a second try.
    fs::remove_file(sandbox.path("n.txt")).unwrap();
    app.undo_last_delete();
    app.settle();
    assert_eq!(sandbox.read("n.txt"), "old\n");
}

#[test]
fn names_with_at_sign_can_be_added_committed_and_deleted() {
    let sandbox = Sandbox::new();
    sandbox.write("icon@2x.png", "png\n");
    let mut app = sandbox.open();
    app.commit.message.set("add icon");
    assert!(commit(&mut app), "{:?}", app.notice);
    assert!(sandbox.status().is_empty());

    sandbox.write("icon@2x.png", "changed\n");
    app.refresh_status();
    app.settle();
    sandbox.delete(&mut app, &["icon@2x.png"]);
    app.undo_last_delete();
    app.settle();
    assert_no_error(&app);
    assert_eq!(sandbox.read("icon@2x.png"), "changed\n");
}

#[test]
fn commit_adds_unversioned_and_removes_missing_files() {
    let sandbox = Sandbox::new();
    sandbox.write("n.txt", "n\n");
    fs::remove_file(sandbox.path("a.txt")).unwrap();
    let mut app = sandbox.open();
    app.active_window = ActiveWindow::Commit;
    app.commit.message.set("both");
    assert!(commit(&mut app), "{:?}", app.notice);
    assert_eq!(app.active_window, ActiveWindow::ChangedFiles);
    let files = sandbox.svn(&["list", &sandbox.url("trunk")]);
    assert_eq!(files, "dir/\nn.txt\n");
}

#[cfg(unix)]
#[test]
fn failed_commit_shows_the_reason_and_keeps_the_message() {
    use std::os::unix::fs::PermissionsExt;

    let sandbox = Sandbox::new();
    let hook = sandbox.root.path().join("repo/hooks/pre-commit");
    fs::write(&hook, "#!/bin/sh\necho ticket number missing >&2\nexit 1\n").unwrap();
    fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).unwrap();
    sandbox.write("n.txt", "n\n");
    let mut app = sandbox.open();
    app.active_window = ActiveWindow::Commit;
    app.commit.message.set("msg");

    assert!(!commit(&mut app));
    assert!(error(&app).contains("ticket number missing"));
    assert_eq!(app.commit.message.text(), "msg");

    // The first try already added the file. That must not break the second.
    fs::remove_file(&hook).unwrap();
    assert!(commit(&mut app), "{:?}", app.notice);
}

#[test]
fn changelist_headers_are_not_listed_as_files() {
    let sandbox = Sandbox::new();
    sandbox.write("a.txt", "edited\n");
    sandbox.svn(&["changelist", "mine", "a.txt"]);
    let app = sandbox.open();
    let paths: Vec<_> = app.file_list.iter().map(|f| &*f.path).collect();
    assert_eq!(paths, ["a.txt"]);
}

#[test]
fn opens_with_the_diff_of_the_selected_file() {
    let sandbox = Sandbox::new();
    sandbox.write("a.txt", "edited\n");
    let app = sandbox.open();
    assert_eq!(app.current_diff_file(), Some("a.txt"));
}

#[test]
fn diff_is_cleared_when_its_file_is_committed() {
    let sandbox = Sandbox::new();
    sandbox.write("a.txt", "edited\n");
    let mut app = sandbox.open();
    app.commit.message.set("msg");
    assert!(commit(&mut app), "{:?}", app.notice);
    assert!(app.current_diff.is_empty());
}

#[test]
fn outside_a_working_copy_the_error_is_shown() {
    let dir = tempfile::tempdir().unwrap();
    let svn = Svn::new(dir.path().to_path_buf());
    let mut app = App::open(svn, Paths::in_home(dir.path().join("home")));
    app.settle();
    assert!(error(&app).contains("not a working copy"));
}

/// Commit twenty numbered lines, then change the first and the last.
fn sandbox_with_two_hunks() -> (Sandbox, String) {
    let sandbox = Sandbox::new();
    let original: String = (1..=20).map(|n| format!("{n}\n")).collect();
    sandbox.write("a.txt", &original);
    sandbox.svn(&["commit", "-m", "numbers"]);
    let edited = original
        .replacen("1\n", "first\n", 1)
        .replace("20\n", "last");
    sandbox.write("a.txt", &edited);
    (sandbox, original)
}

#[test]
fn reverts_only_the_current_hunk() {
    let (sandbox, original) = sandbox_with_two_hunks();
    let mut app = sandbox.open();
    app.active_window = ActiveWindow::Diff;

    app.scroll_diff_next_hunk();
    app.scroll_diff_next_hunk();
    app.revert_current_hunk();
    assert_eq!(app.active_window, ActiveWindow::ConfirmRevertHunk);
    app.confirm_revert_hunk();
    app.settle();
    assert_no_error(&app);
    assert_eq!(
        sandbox.read("a.txt"),
        original.replacen("1\n", "first\n", 1)
    );

    app.revert_current_hunk();
    app.confirm_revert_hunk();
    app.settle();
    assert_no_error(&app);
    assert_eq!(sandbox.read("a.txt"), original);
    assert!(sandbox.status().is_empty());
    assert!(app.current_diff.is_empty());
}

#[test]
fn hunk_revert_refuses_a_file_that_changed_meanwhile() {
    let (sandbox, _) = sandbox_with_two_hunks();
    let mut app = sandbox.open();

    app.revert_current_hunk();
    assert!(app.hunk_target.is_some());
    sandbox.write("a.txt", "new\n");
    app.confirm_revert_hunk();
    app.settle();
    assert!(error(&app).contains("does not match"));
    assert_eq!(sandbox.read("a.txt"), "new\n");
}

#[test]
fn hunk_revert_keeps_other_encodings_and_line_endings() {
    let sandbox = Sandbox::new();
    fs::write(sandbox.path("a.txt"), b"bl\xe5\r\ngr\xf8n\r\n").unwrap();
    sandbox.svn(&["commit", "-m", "latin-1"]);
    fs::write(sandbox.path("a.txt"), b"bl\xe5\r\nr\xf8d\r\n").unwrap();
    let mut app = sandbox.open();
    app.revert_current_hunk();
    app.confirm_revert_hunk();
    app.settle();
    assert_no_error(&app);
    let content = fs::read(sandbox.path("a.txt")).unwrap();
    assert_eq!(content, b"bl\xe5\r\ngr\xf8n\r\n");
}

fn branch_names(app: &App) -> Vec<&str> {
    app.branch_list.iter().map(|b| &*b.name).collect()
}

fn current_branch(app: &App) -> &str {
    let mut current = app.branch_list.iter().filter(|b| b.is_current);
    let branch = current.next().expect("no current branch");
    assert!(current.next().is_none());
    &branch.name
}

fn switch(app: &mut App, name: &str) {
    let i = app.branch_list.iter().position(|b| b.name == name);
    app.branch_list_state.select(Some(i.unwrap()));
    app.switch_to_selected_branch();
    app.confirm_switch();
    app.settle();
}

#[test]
fn switches_to_a_branch_and_back_with_local_changes() {
    let sandbox = Sandbox::new();
    let trunk = sandbox.url("trunk");
    for name in ["feat", "50%25%20off@v2"] {
        let url = sandbox.url(&format!("branches/{name}@"));
        sandbox.svn(&["copy", "-m", "branch", &trunk, &url]);
    }
    sandbox.write("a.txt", "edited\n");
    let mut app = sandbox.open();
    assert_eq!(branch_names(&app), ["trunk", "50% off@v2", "feat"]);
    assert_eq!(current_branch(&app), "trunk");

    for name in ["feat", "50% off@v2", "trunk"] {
        switch(&mut app, name);
        assert_no_error(&app);
        assert_eq!(current_branch(&app), name);
        assert_eq!(sandbox.read("a.txt"), "edited\n");
        assert_eq!(branch_names(&app).len(), 3);
    }
}

#[test]
fn switching_from_a_subfolder_switches_the_whole_working_copy() {
    let sandbox = Sandbox::new();
    let feat = sandbox.url("branches/feat");
    sandbox.svn(&["copy", "-m", "branch", &sandbox.url("trunk"), &feat]);
    let svn = Svn::new(sandbox.path("dir"));
    let mut app = App::open(svn, Paths::in_home(sandbox.root.path().join("home")));
    app.settle();
    switch(&mut app, "feat");
    assert_no_error(&app);
    let url = sandbox.svn(&["info", "--show-item", "url"]);
    assert_eq!(url.trim(), feat);
}

#[test]
fn switching_with_a_conflict_says_so() {
    let sandbox = Sandbox::new();
    let feat = sandbox.url("branches/feat");
    sandbox.svn(&["copy", "-m", "branch", &sandbox.url("trunk"), &feat]);
    sandbox.write("a.txt", "trunk\n");
    sandbox.svn(&["commit", "-m", "trunk change"]);
    sandbox.write("a.txt", "local\n");
    let mut app = sandbox.open();
    switch(&mut app, "feat");
    assert!(error(&app).contains("with conflicts"));
    assert_eq!(current_branch(&app), "feat");
}

#[test]
fn test_discarding_an_unversioned_file_can_be_undone() {
    let sandbox = Sandbox::new();
    sandbox.write("new.txt", "new\n");
    let mut app = sandbox.open();
    app.svn_revert_marked();
    assert_eq!(app.active_window, ActiveWindow::ConfirmDelete);
    app.confirm_delete();
    app.settle();
    assert!(!sandbox.path("new.txt").exists());
    app.undo_last_delete();
    app.settle();
    assert_no_error(&app);
    assert_eq!(sandbox.read("new.txt"), "new\n");
}

#[test]
fn test_auto_refresh_keeps_the_place_and_announces_new_revisions() {
    let sandbox = Sandbox::new();
    sandbox.write("a.txt", "changed\n");
    let mut app = sandbox.open();
    app.revision_list_state.select(Some(1));
    let selected = app.revision_list[1].revision.clone();

    sandbox.write("0.txt", "sorts before a.txt\n");
    let url = sandbox.url("branches/other");
    sandbox.svn(&["mkdir", "-m", "from a colleague", &url]);
    // The log covers the current folder only, so commit something there too.
    let url = sandbox.url("trunk/folder");
    sandbox.svn(&["mkdir", "-m", "their folder", &url]);
    app.load_status(true);
    app.load_log(true);
    app.settle();

    assert_eq!(app.path_under_cursor(), Some("a.txt"));
    assert_eq!(app.current_diff_file(), Some("a.txt"));
    let row = app.revision_list_state.selected().unwrap();
    assert_eq!(app.revision_list[row].revision, selected);
    assert!(app.newer_revisions() > 0);
    let notice = &app.notice.as_ref().unwrap().text;
    assert!(notice.contains("their folder"), "{notice}");
}

#[test]
fn test_failed_background_refresh_keeps_the_lists() {
    let sandbox = Sandbox::new();
    sandbox.write("a.txt", "changed\n");
    let mut app = sandbox.open();
    let repo = sandbox.root.path().join("repo");
    fs::rename(&repo, sandbox.root.path().join("offline")).unwrap();
    app.load_log(true);
    app.settle();
    assert_no_error(&app);
    assert!(!app.revision_list.is_empty());
    let failed = &app.svn.command_log().latest(1)[0];
    assert!(failed.text.starts_with("svn log") && failed.error.is_some());
}

#[test]
fn test_moving_on_replaces_the_diff_that_is_loading() {
    let sandbox = Sandbox::new();
    sandbox.write("a.txt", "changed a\n");
    sandbox.write("dir/b.txt", "changed b\n");
    let mut app = sandbox.open();
    for _ in 0..4 {
        app.next_file();
    }
    app.settle();
    let shown = app.current_diff_file().map(str::to_string);
    assert_eq!(shown.as_deref(), app.path_under_cursor());
    assert_no_error(&app);
}

fn go_to(app: &mut App, number: &str) {
    app.focus(ActiveWindow::Revisions);
    app.settle();
    app.revision_prompt = Some(number.to_string());
    app.go_to_typed_revision();
    app.settle();
}

fn selected(app: &App) -> &str {
    &app.revision_list[app.revision_list_state.selected().unwrap()].revision
}

#[test]
fn test_go_to_a_revision_that_is_not_loaded() {
    let sandbox = Sandbox::new();
    for i in 0..4 {
        sandbox.write("a.txt", &format!("version {i}\n"));
        sandbox.svn(&["commit", "-m", "change"]);
    }
    let mut app = sandbox.open();
    app.revision_log_limit = 2;
    app.refresh_log();
    app.settle();
    assert_eq!(app.revision_list.len(), 2);

    go_to(&mut app, "3");
    assert_eq!(selected(&app), "r3");
    assert_eq!(app.log_from.as_deref(), Some("3"));
    assert_eq!(app.diff_source, DiffSource::Revision("3".into()));
    let diff: Vec<String> = app.current_diff.iter().map(|l| l.to_string()).collect();
    assert!(diff.contains(&"+version 0".to_string()), "{diff:?}");

    // Esc goes back to the newest.
    app.go_back();
    app.settle();
    assert_eq!(selected(&app), "r6");

    // One that is in the list doesn't load anything.
    go_to(&mut app, "05");
    assert_eq!(selected(&app), "r5");
    assert_eq!(app.log_from, None);
}

#[test]
fn test_go_to_a_revision_that_does_not_exist() {
    let sandbox = Sandbox::new();
    let mut app = sandbox.open();
    let before = selected(&app).to_string();
    go_to(&mut app, "99");
    assert!(error(&app).contains("99"));
    assert_eq!(selected(&app), before);
    go_to(&mut app, "0");
    assert!(error(&app).contains("no revision 0"));
}

#[test]
fn test_go_to_a_revision_outside_this_folder() {
    let sandbox = Sandbox::new();
    let trunk = sandbox.url("trunk");
    let branch = sandbox.url("branches/other");
    sandbox.svn(&["copy", "-m", "branch", &trunk, &branch]);
    let other = sandbox.root.path().join("other");
    let checkout = ["checkout", &branch, other.to_str().unwrap()];
    run("svn", &checkout, sandbox.path(""));
    fs::write(other.join("a.txt"), "on the branch\n").unwrap();
    run("svn", &["commit", "-m", "elsewhere"], other);

    let mut app = sandbox.open();
    go_to(&mut app, "4");
    assert_no_error(&app);
    assert_eq!(selected(&app), "r4");
    let diff: Vec<String> = app.current_diff.iter().map(|l| l.to_string()).collect();
    assert!(diff.contains(&"+on the branch".to_string()), "{diff:?}");
    app.focus(ActiveWindow::RevisionFiles);
    app.settle();
    assert!(app.revision_files[0].path.ends_with("branches/other/a.txt"));
}

impl Sandbox {
    /// Commit `content` for `a.txt` from another working copy.
    fn commit_as_colleague(&self, content: &str) {
        let other = self.root.path().join("other");
        if !other.exists() {
            let args = ["checkout", &self.url("trunk"), "other"];
            run("svn", &args, self.root.path().into());
        }
        run("svn", &["update"], other.clone());
        fs::write(other.join("a.txt"), content).unwrap();
        run("svn", &["commit", "-m", "by a colleague"], other);
    }

    /// An app where updating has caused a conflict in `a.txt`.
    fn open_with_conflict(&self) -> App {
        self.commit_as_colleague("one\ntheirs\n");
        self.write("a.txt", "one\nmine\n");
        let mut app = self.open();
        app.update_to_newest();
        app.settle();
        app
    }
}

/// Put the cursor in the Files panel on `path`.
fn select_file(app: &mut App, path: &str) {
    let is_it = |node: &FileTreeNode| match node {
        FileTreeNode::File { path: p, .. } | FileTreeNode::Dir { path: p, .. } => p == path,
    };
    let row = app.visible_items.iter().position(is_it);
    app.file_list_state.select(Some(row.expect(path)));
}

fn listed_files(app: &App) -> Vec<(&str, &str)> {
    app.file_list
        .iter()
        .map(|f| (f.status.as_str(), f.path.as_str()))
        .collect()
}

fn revisions(app: &App) -> Vec<&str> {
    app.revision_list
        .iter()
        .map(|r| r.revision.as_str())
        .collect()
}

fn diff_text(app: &App) -> String {
    let lines: Vec<String> = app.current_diff.iter().map(|l| l.to_string()).collect();
    lines.join("\n")
}

#[test]
fn update_brings_the_newest_revision() {
    let sandbox = Sandbox::new();
    sandbox.commit_as_colleague("one\ntheirs\n");
    let mut app = sandbox.open();
    app.update_to_newest();
    app.settle();
    assert_no_error(&app);
    assert_eq!(app.notice.as_ref().unwrap().text, "Updated to r3");
    assert_eq!(sandbox.read("a.txt"), "one\ntheirs\n");
    app.update_to_newest();
    app.settle();
    assert_eq!(
        app.notice.as_ref().unwrap().text,
        "Already up to date at r3"
    );
}

#[test]
fn commit_during_a_conflict_adds_nothing() {
    let sandbox = Sandbox::new();
    let mut app = sandbox.open_with_conflict();
    assert!(error(&app).contains("Press e"));
    sandbox.write("new.txt", "new\n");
    app.refresh_status();
    app.settle();
    // SVN's own files are left out.
    assert_eq!(listed_files(&app), [("C", "a.txt"), ("?", "new.txt")]);

    let before = sandbox.status();
    app.commit.message.set("all");
    assert!(!commit(&mut app));
    assert!(error(&app).contains("a.txt"));
    assert_eq!(sandbox.status(), before);
}

#[test]
fn resolve_asks_while_there_are_conflict_markers() {
    let sandbox = Sandbox::new();
    let mut app = sandbox.open_with_conflict();
    select_file(&mut app, "a.txt");
    app.mark_as_resolved();
    assert_eq!(app.active_window, ActiveWindow::ConfirmResolve);
    app.close_popup();
    assert_eq!(app.active_window, ActiveWindow::ChangedFiles);

    sandbox.write("a.txt", "one\nboth\n");
    app.mark_as_resolved();
    app.settle();
    assert_no_error(&app);
    assert_eq!(listed_files(&app), [("M", "a.txt")]);
    assert_eq!(sandbox.status(), ["M       a.txt"]);
    app.commit.message.set("resolved");
    assert!(commit(&mut app));
}

#[test]
fn tree_conflict_can_be_resolved() {
    let sandbox = Sandbox::new();
    let trunk_file = sandbox.url("trunk/a.txt");
    sandbox.svn(&["delete", "-m", "gone", &trunk_file]);
    sandbox.write("a.txt", "edited\n");
    let mut app = sandbox.open();
    app.update_to_newest();
    app.settle();
    assert!(error(&app).contains("conflicts"));
    assert_eq!(listed_files(&app), [("C", "a.txt")]);
    select_file(&mut app, "a.txt");
    app.mark_as_resolved();
    app.settle();
    assert_no_error(&app);
    assert_eq!(listed_files(&app), [("A", "a.txt")]);
}

#[test]
fn history_lists_only_the_revisions_of_the_file() {
    let sandbox = Sandbox::new();
    sandbox.commit_as_colleague("one\ntheirs\n");
    sandbox.write("dir/b.txt", "changed\n");
    sandbox.svn(&["commit", "-m", "only b"]);
    sandbox.write("a.txt", "one\nmine\n");
    let mut app = sandbox.open();
    assert_eq!(revisions(&app), ["r4", "r3", "r2", "r1"]);

    select_file(&mut app, "a.txt");
    app.show_file_history();
    app.settle();
    assert_no_error(&app);
    assert_eq!(app.active_window, ActiveWindow::Revisions);
    assert_eq!(revisions(&app), ["r3", "r2"]);
    assert!(diff_text(&app).contains("+theirs"));
    // r2 added b.txt too, but this is about a.txt.
    app.move_down();
    app.settle();
    assert!(diff_text(&app).contains("+two"));
    assert!(!diff_text(&app).contains("b.txt"));
    // Blame goes back to the file as it was in this revision.
    app.show_blame();
    app.settle();
    assert!(diff_text(&app).contains(" two"));
    app.go_back();
    app.settle();
    assert!(diff_text(&app).contains("+two"));

    // Reloading keeps the history, and Esc ends it.
    app.refresh_all();
    app.settle();
    assert_eq!(revisions(&app), ["r3", "r2"]);
    app.go_back();
    app.settle();
    assert_eq!(revisions(&app), ["r4", "r3", "r2", "r1"]);
    assert_eq!(app.diff_source, DiffSource::Revision("4".into()));
}

#[test]
fn history_and_blame_work_for_a_deleted_or_moved_file() {
    let sandbox = Sandbox::new();
    sandbox.svn(&["move", "a.txt", "moved@2.txt"]);
    sandbox.svn(&["commit", "-m", "move"]);
    sandbox.svn(&["update"]);
    let mut app = sandbox.open();
    app.focus(ActiveWindow::RevisionFiles);
    app.settle();
    for (name, history, blame) in [
        ("a.txt", ["r2"].as_slice(), "     2"),
        ("moved@2.txt", &["r3", "r2"], "     2"),
    ] {
        app.focus(ActiveWindow::RevisionFiles);
        app.settle();
        let row = app
            .revision_files
            .iter()
            .position(|f| f.path.ends_with(name));
        app.select_row(row.expect(name));
        app.settle();
        app.show_blame();
        app.settle();
        assert!(diff_text(&app).lines().nth(1).unwrap().starts_with(blame));
        app.go_back();
        app.settle();
        assert_eq!(app.active_window, ActiveWindow::RevisionFiles);
        app.show_file_history();
        app.settle();
        assert_no_error(&app);
        assert_eq!(revisions(&app), history, "{name}");
        app.go_back();
        app.settle();
    }
}

#[test]
fn blame_leads_to_the_revision_of_a_line() {
    let sandbox = Sandbox::new();
    sandbox.commit_as_colleague("one\ntheirs\n");
    sandbox.svn(&["update"]);
    sandbox.write("a.txt", "one\ntheirs\nnot committed\n");
    let mut app = sandbox.open();
    select_file(&mut app, "a.txt");
    app.show_blame();
    app.settle();
    assert_eq!(app.active_window, ActiveWindow::Diff);

    app.select_row(3);
    app.go_to_blamed_revision();
    assert!(error(&app).contains("not been committed"));
    app.select_row(2);
    app.go_to_blamed_revision();
    app.settle();
    assert_eq!(app.active_window, ActiveWindow::Revisions);
    assert_eq!(app.selected_revision_number().as_deref(), Some("3"));
    assert_eq!(app.diff_source, DiffSource::Revision("3".into()));
}

#[test]
fn unversioned_files_have_no_history() {
    let sandbox = Sandbox::new();
    sandbox.write("new.txt", "new\n");
    let mut app = sandbox.open();
    app.show_file_history();
    assert!(error(&app).contains("not under version control"));
    app.show_blame();
    assert_eq!(app.active_window, ActiveWindow::ChangedFiles);
}

#[test]
fn clean_up_works_from_a_subfolder() {
    let sandbox = Sandbox::new();
    let svn = Svn::new(sandbox.path("dir"));
    let mut app = App::open(svn, Paths::in_home(sandbox.root.path().join("home")));
    app.settle();
    app.ask_to_clean_up();
    app.confirm_clean_up();
    app.settle();
    assert_no_error(&app);
    assert_eq!(app.active_window, ActiveWindow::ChangedFiles);
}
