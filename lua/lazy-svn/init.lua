local M = {}

--- Returns the absolute path to the lazySVN release binary.
--- The binary is located at `target/release/lazySVN` inside the plugin directory.
---@return string|nil
local function binary_path()
	local info = debug.getinfo(1, "S")
	local source = info and info.source
	if not source or source:sub(1, 1) ~= "@" then
		return nil
	end
	local plugin_dir = vim.fn.fnamemodify(source:sub(2), ":h:h:h")
	return plugin_dir .. "/target/release/lazysvn"
end

--- Open lazySVN in a Snacks terminal window.
--- The binary must have been built beforehand via the lazy.nvim build hook
--- (`cargo build --release`).
function M.open()
	local bin = binary_path()
	if not bin then
		vim.notify("lazySVN: could not determine plugin directory.", vim.log.levels.ERROR)
		return
	end
	if vim.fn.filereadable(bin) == 0 then
		vim.notify(
			"lazySVN: binary not found. Please rebuild the plugin with ':Lazy build lazy-svn'.",
			vim.log.levels.ERROR
		)
		return
	end
	local ok, snacks = pcall(require, "snacks")
	if not ok then
		vim.notify("lazySVN: snacks.nvim is required but not available.", vim.log.levels.ERROR)
		return
	end

	if vim.v.servername and vim.v.servername ~= "" then
		vim.env.NVIM = vim.v.servername
	end

	snacks.terminal(bin)
end

--- Open two files in a Neovim diff view.
--- This is called from the Rust binary via `nvim --remote-expr`.
---@param left string
---@param right string
---@param title string
---@return integer
function M.open_diff(left, right, title)
	if not left or not right then
		vim.notify("lazySVN: missing diff file paths.", vim.log.levels.ERROR)
		return 0
	end

	vim.schedule(function()
		vim.cmd("tabnew " .. vim.fn.fnameescape(left))
		vim.cmd("vert diffsplit " .. vim.fn.fnameescape(right))

		local right_win = vim.api.nvim_get_current_win()
		vim.wo[right_win].number = true
		vim.wo[right_win].relativenumber = false
		vim.bo.readonly = true
		vim.bo.modifiable = false
		vim.bo.bufhidden = "wipe"

		vim.cmd("wincmd h")
		local left_win = vim.api.nvim_get_current_win()
		vim.wo[left_win].number = true
		vim.wo[left_win].relativenumber = false
		vim.bo.readonly = true
		vim.bo.modifiable = false
		vim.bo.bufhidden = "wipe"

		if title and title ~= "" then
			vim.api.nvim_echo({ { "lazySVN diff: " .. title, "Title" } }, false, {})
		end
	end)

	return 1
end

--- Put one version of a file in a diff window.
---@param win integer
---@param path string
---@param label string
local function show_version(win, path, label)
	vim.api.nvim_win_call(win, function()
		vim.cmd("diffoff")
		vim.cmd("noswapfile edit " .. vim.fn.fnameescape(path))
		vim.bo.readonly = true
		vim.bo.modifiable = false
		vim.bo.buflisted = false
		vim.bo.bufhidden = "wipe"
		vim.wo.winbar = label:gsub("%%", "%%%%")
	end)
end

--- Open every file that changed in a revision in a new tab: a list of the
--- files, and next to it both versions of one of them in diff mode.
--- This is called from the Rust binary via `nvim --remote-expr`. `dir` holds the
--- files, as described in `src/export.rs`. It is removed when the tab closes.
---@param dir string
---@param revision string
---@return integer
function M.open_revision(dir, revision)
	vim.schedule(function()
		local files = {}
		local lines = {}
		local width = 28
		for _, line in ipairs(vim.fn.readfile(dir .. "/files")) do
			local status, path = line:match("^(%a)\t(.*)$")
			if path then
				table.insert(files, { status = status, path = path })
				table.insert(lines, status .. " " .. path)
				width = math.max(width, vim.fn.strdisplaywidth(path) + 4)
			end
		end

		vim.cmd("tabnew")
		local tab = vim.api.nvim_get_current_tabpage()
		vim.bo.bufhidden = "wipe"
		local new_win = vim.api.nvim_get_current_win()
		vim.cmd("leftabove vsplit")
		local old_win = vim.api.nvim_get_current_win()
		vim.cmd("leftabove vsplit")
		local list_win = vim.api.nvim_get_current_win()
		local list = vim.api.nvim_create_buf(false, true)
		vim.api.nvim_win_set_buf(list_win, list)
		vim.api.nvim_buf_set_lines(list, 0, -1, false, lines)
		vim.bo[list].modifiable = false
		vim.bo[list].bufhidden = "wipe"
		vim.wo[list_win].number = false
		vim.wo[list_win].relativenumber = false
		vim.wo[list_win].wrap = false
		vim.wo[list_win].cursorline = true
		vim.wo[list_win].winfixwidth = true
		vim.wo[list_win].winbar = "r" .. revision .. "  Tab: next  q: close"
		vim.api.nvim_win_set_width(list_win, math.min(width, 45))
		vim.cmd("wincmd =")

		local before = "r" .. (tonumber(revision) - 1)
		local current = 0
		local show

		local function map_keys(buf)
			local function map(key, action, description)
				vim.keymap.set("n", key, action, { buffer = buf, nowait = true, desc = "lazySVN: " .. description })
			end
			map("<Tab>", function()
				show(current % #files + 1)
			end, "next file")
			map("<S-Tab>", function()
				show((current - 2) % #files + 1)
			end, "previous file")
			map("q", function()
				vim.cmd("tabclose")
			end, "close")
		end

		show = function(index)
			local windows_open = vim.api.nvim_win_is_valid(old_win) and vim.api.nvim_win_is_valid(new_win)
			if not files[index] or not windows_open then
				return
			end
			current = index
			local file = files[index]
			local old_label = file.status == "A" and "did not exist" or before
			local new_label = file.status == "D" and "deleted" or ("r" .. revision)
			show_version(old_win, dir .. "/old/" .. file.path, file.path .. " (" .. old_label .. ")")
			show_version(new_win, dir .. "/new/" .. file.path, file.path .. " (" .. new_label .. ")")
			for _, win in ipairs({ old_win, new_win }) do
				map_keys(vim.api.nvim_win_get_buf(win))
				vim.api.nvim_win_call(win, function()
					vim.cmd("diffthis")
				end)
			end
			if vim.api.nvim_win_is_valid(list_win) then
				vim.api.nvim_win_set_cursor(list_win, { index, 0 })
			end
			-- Start at the first change.
			vim.api.nvim_win_call(new_win, function()
				vim.cmd("normal! gg")
				vim.cmd("diffupdate")
				if vim.fn.diff_hlID(1, 1) == 0 and vim.fn.diff_filler(1) == 0 then
					pcall(vim.cmd, "normal! ]c")
				end
			end)
		end

		map_keys(list)
		vim.keymap.set("n", "<CR>", function()
			show(vim.api.nvim_win_get_cursor(list_win)[1])
		end, { buffer = list, desc = "lazySVN: show this file" })

		vim.api.nvim_create_autocmd({ "TabClosed", "VimLeavePre" }, {
			callback = function(event)
				if event.event == "TabClosed" and vim.api.nvim_tabpage_is_valid(tab) then
					return false
				end
				vim.fn.delete(dir, "rf")
				return true
			end,
		})

		show(1)
		vim.api.nvim_set_current_win(#files > 1 and list_win or new_win)
	end)

	return 1
end

--- Open a commit message in a window on top of lazySVN. When it is closed, a
--- file next to it tells lazySVN whether the message was saved.
--- This is called from the Rust binary via `nvim --remote-expr`.
---@param path string
---@param commits boolean Whether lazySVN commits right after saving
---@return integer
function M.open_message(path, commits)
	vim.schedule(function()
		local previous_win = vim.api.nvim_get_current_win()
		local width = math.max(math.min(vim.o.columns - 10, 100), 20)
		local height = math.max(vim.o.lines - 10, 5)
		local win = vim.api.nvim_open_win(vim.api.nvim_create_buf(false, true), true, {
			relative = "editor",
			width = width,
			height = height,
			col = math.floor((vim.o.columns - width) / 2),
			row = math.max(math.floor((vim.o.lines - height) / 2) - 1, 0),
			border = "rounded",
			-- Above the window of lazySVN, which may float too.
			zindex = 60,
		})
		vim.cmd("stopinsert")
		vim.cmd("noswapfile edit " .. vim.fn.fnameescape(path))
		local buf = vim.api.nvim_get_current_buf()
		vim.bo[buf].bufhidden = "wipe"
		vim.bo[buf].buflisted = false
		if commits then
			vim.wo[win].winbar = "Commit message   :wq commits, :q! cancels"
		else
			vim.wo[win].winbar = "Commit message   :wq goes back to lazySVN, :q! drops your edits"
		end

		local result = "cancelled"
		vim.api.nvim_create_autocmd("BufWritePost", {
			buffer = buf,
			callback = function()
				result = "saved"
			end,
		})
		vim.api.nvim_create_autocmd("BufWipeout", {
			buffer = buf,
			once = true,
			callback = function()
				vim.fn.writefile({ result }, vim.fn.fnamemodify(path, ":r") .. ".closed")
				-- Go back to lazySVN, ready to type.
				vim.schedule(function()
					if vim.api.nvim_win_is_valid(previous_win) then
						vim.api.nvim_set_current_win(previous_win)
						if vim.bo.buftype == "terminal" then
							vim.cmd("startinsert")
						end
					end
				end)
			end,
		})
	end)

	return 1
end

--- Open a file of the working copy to edit it, in the tab that has it already
--- or else in a new one.
--- This is called from the Rust binary via `nvim --remote-expr`.
---@param path string
---@param line integer
---@return integer
function M.edit_file(path, line)
	vim.schedule(function()
		vim.cmd("stopinsert")
		vim.cmd("tab drop " .. vim.fn.fnameescape(path))
		-- SVN may have changed it since it was opened.
		vim.cmd("checktime")
		pcall(vim.api.nvim_win_set_cursor, 0, { line, 0 })
		vim.cmd("normal! zvzz")
	end)

	return 1
end

--- Setup the plugin.
--- Creates the `:LazySVN` user command.
---@param opts? table
function M.setup(opts)
	opts = opts or {}
	vim.api.nvim_create_user_command("LazySVN", M.open, { desc = "Open lazySVN TUI" })
end

return M
