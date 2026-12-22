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

Press `?` in the app for the full list.

| Key | Where | Action |
|-----|-------|--------|
| `j` / `k` | everywhere | Move down / up, or scroll the diff |
| `Tab`, `1`–`4` | everywhere | Switch between panels |
| `r` | all but Files | Refresh everything |
| `?` / `q` | everywhere | Help / quit |
| `Space` | Files | Mark a file, or everything in a folder |
| `Enter` | Files | Fold or unfold a folder |
| `a` | Files | Add marked files, or all unversioned files if none are marked |
| `c` | Files | Commit marked files, or everything if none are marked. `Ctrl+S` sends it |
| `d` / `u` | Files | Delete / undo the last delete |
| `r` | Files | Revert the file or folder under the cursor |
| `i` | Files | Hide the file by adding it to `~/.config/lazysvn/ignore` |
| `Enter` | Branches | Switch the working copy to the branch |
| `Enter` | Revisions | Update to the revision |
| `f` | Revisions | Browse the files changed in the revision |
| `l` | Revisions | Load 50 more revisions |
| `{` / `}` | Diff | Previous / next hunk |
| `x` | Diff | Revert the highlighted hunk |
| `o` | Diff | Open the diff in Neovim |

The Branches panel expects the usual layout, with `trunk` and `branches` next to each other.

## Development

`cargo test` runs the real `svn` and `svnadmin` against temporary repositories, so Subversion has to be installed.
