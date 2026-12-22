//! SVN runs lazySVN itself to hand over the files of a revision. The unit tests
//! can't cover that, because there the running program is the test runner.

use std::fs;
use std::path::Path;
use std::process::Command;

fn run(program: &str, args: &[&str], dir: &Path) {
    let output = Command::new(program)
        .args(args)
        .current_dir(dir)
        .env("LAZYSVN_EXPORT_DIR", dir.join("export"))
        .output()
        .unwrap();
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{program} {args:?}: {error}");
}

#[test]
fn test_svn_hands_over_the_files_of_a_revision() {
    let root = tempfile::tempdir().unwrap();
    let root = root.path();
    let url = format!("file://{}/repo", root.display());
    let wc = root.join("wc");
    run("svnadmin", &["create", "repo"], root);
    run("svn", &["checkout", &url, "wc"], root);
    fs::create_dir(wc.join("dir")).unwrap();
    fs::write(wc.join("dir/edited file"), "old\n").unwrap();
    fs::write(wc.join("deleted"), "gone\n").unwrap();
    run("svn", &["add", "dir", "deleted"], &wc);
    run("svn", &["commit", "-m", "one"], &wc);
    fs::write(wc.join("dir/edited file"), "new\n").unwrap();
    fs::write(wc.join("added"), "added\n").unwrap();
    run("svn", &["add", "added"], &wc);
    run("svn", &["delete", "deleted"], &wc);
    run("svn", &["commit", "-m", "two"], &wc);

    fs::create_dir(root.join("export")).unwrap();
    let program = env!("CARGO_BIN_EXE_lazysvn");
    run(
        "svn",
        &["diff", "-c", "2", "--diff-cmd", program, &url],
        root,
    );

    let read = |path: &str| fs::read_to_string(root.join("export").join(path)).unwrap();
    let list = read("files");
    let mut files: Vec<&str> = list.lines().collect();
    files.sort_unstable();
    assert_eq!(files, ["A\tadded", "D\tdeleted", "M\tdir/edited file"]);
    assert_eq!(read("old/dir/edited file"), "old\n");
    assert_eq!(read("new/dir/edited file"), "new\n");
    assert_eq!(read("old/deleted"), "gone\n");
    assert_eq!(read("new/deleted"), "");
}
