# lazy-svn

A Neovim plugin that opens the vibe-coded lazySVN TUI (built in Rust) inside a [snacks.nvim](https://github.com/folke/snacks.nvim) terminal window.

## Requirements

- [lazy.nvim](https://github.com/folke/lazy.nvim)
- [snacks.nvim](https://github.com/folke/snacks.nvim)
- Rust toolchain (`cargo`) available on `PATH` at install time

## Installation

Add the following to your lazy.nvim plugin list:

```lua
{
  "jaller698/lazy-svn",
  build = "cargo build --release",
  dependencies = {
    "folke/snacks.nvim",
  },
  config = true,
}
```

The `build` step compiles the Rust binary **once on install** (or when you run `:Lazy build lazy-svn`). The binary is **not** recompiled each time you open the TUI.

## Usage

### User command

```
:LazySVN
```

Opens the lazySVN TUI in a snacks terminal window.

When opened via `:LazySVN`, the plugin exports `NVIM` from Neovim's `v:servername` so file diffs can be opened back in the current Neovim instance.

### Suggested keymaps

Add a keymap in your config to open lazySVN quickly:

```lua
{
  "jaller698/lazy-svn",
  build = "cargo build --release",
  dependencies = {
    "folke/snacks.nvim",
  },
  keys = {
    { "<leader>sv", "<cmd>LazySVN<cr>", desc = "Open lazySVN" },
  },
  config = true,
}
```

Or set it up manually in your keymaps:

```lua
vim.keymap.set("n", "<leader>sv", "<cmd>LazySVN<cr>", { desc = "Open lazySVN" })
```

## Keybindings inside lazySVN

The keys follow [lazygit](https://github.com/jesseduffield/lazygit) where it has the same action. The bottom line shows the main keys of the current panel, and `?` lists all of them.

| Key | Where | Action |
|-----|-------|--------|
| `j` / `k`, `↓` / `↑` | everywhere | Move down / up, or scroll the diff |
| `,` / `.`, `<` / `>` | everywhere | Previous / next page, top / bottom |
| `h` / `l`, `←` / `→`, `Tab` | side panels | Previous / next panel |
| `1`, `2`, `3`, `0` or `4` | everywhere | Go to Files, Branches, Revisions or Diff |
| `J` / `K`, `PgDn` / `PgUp` | everywhere | Scroll the diff from any panel |
| `/`, then `n` / `N` | everywhere | Search in the panel, next / previous match |
| `r` | everywhere | Refresh everything |
| `@` | everywhere | Show or hide the command log |
| `Esc` | everywhere | Go back, or end the search |
| `?` / `q` | everywhere | Help / quit |
| `Space` / `a` | Files | Mark a file or folder / mark everything |
| `Enter` | Files | Go to the diff of a file, or fold a folder |
| `c` | Files | Commit marked files, or everything if none are marked. `Ctrl+S` sends it |
| `C` | Files | Commit, writing the message in Neovim. Saving and closing it commits |
| `d` | Files | Discard the changes in the file or folder under the cursor |
| `A` | Files | Add marked files to SVN, or all unversioned files if none are marked |
| `D` / `z` | Files | Delete from SVN / undo the last delete |
| `i` | Files | Hide the file by adding it to `~/.config/lazysvn/ignore` |
| `Space` or `Enter` | Branches | Switch the working copy to the branch |
| `Enter` | Revisions | Browse the files changed in the revision |
| `Space` | Revisions | Update the working copy to the revision |
| `L` | Revisions | Load 50 more revisions. This also happens at the end of the list |
| `g` | Revisions | Go to a revision by its number. `Esc` returns to the newest |
| `o` | Revisions | Open the whole revision in Neovim's diff mode |
| `h` / `l`, `←` / `→` | Diff | Previous / next hunk |
| `d` | Diff | Discard the highlighted hunk |
| `o` | Diff, files in a revision | Open the diff in Neovim |

A revision opens in its own tab, with a list of the changed files. There, `Tab` and `Shift+Tab` go to the next and previous file, `Enter` opens the file under the cursor in the list, and `q` closes the tab. Binary files are left out.

The commit window has the usual editing keys:

| Key | Action |
|-----|--------|
| `Ctrl+S` | Commit |
| `Ctrl+O` | Continue in Neovim. Saving and closing it brings the message back |
| `Ctrl+←` / `Ctrl+→` | Previous / next word |
| `Ctrl+A` / `Ctrl+E`, `Home` / `End` | Start / end of the line |
| `Ctrl+W`, `Ctrl+U`, `Ctrl+K` | Delete the word, or to the start or end of the line |
| `Ctrl+Z` / `Ctrl+Y` | Undo / redo |
| `Tab` | Next field |
| `Esc` | Close, keeping the message as a draft |

In Neovim the message has the file type `gitcommit`. A language server that is set up for Git commit messages, such as `harper_ls`, checks it too.

Outside Neovim, `C` and `Ctrl+O` use the editor in `$SVN_EDITOR`, `$VISUAL` or `$EDITOR`.

The mouse works too: click a panel or a row, and scroll with the wheel.

SVN runs in the background. Changed files are reloaded every 10 seconds, and new revisions are fetched every minute.

The Branches panel expects the usual layout, with `trunk` and `branches` next to each other.

## Development

All keys are in one table in `src/keys.rs`. The help and the bottom line are made from it.

`cargo test` runs the real `svn` and `svnadmin` against temporary repositories, so Subversion has to be installed.
