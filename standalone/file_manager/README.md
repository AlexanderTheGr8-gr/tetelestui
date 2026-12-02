# File manager

Run from the directory you want to browse:

```bash
tetelestui /path/to/standalone/file_manager/file_manager.json
```

The application is a single schema. Tab switches between the path field and advanced table. Enter visits the typed path or the directory under the cursor. F7 opens the parent, F5 refreshes. Hidden entries are included. Space selects entries; A/a and I/i act on all/visible rows; Ctrl+Space marks a range.

F2 renames one selected entry, F3 copies, F4 moves, F6 makes a directory, and F8 deletes selected files or empty directories. Each operation has an explicit confirmation screen. Copy and move destinations must exist; relative paths resolve against the browsed directory. Existing destinations are not overwritten. Directory copies are recursive, deletion is nonrecursive. Escape cancels the confirmation or quits browsing; completed filesystem changes are not undone. Symbolic links are not followed when browsing or copying.

The schema declares its five mutation permissions; no external launcher is required.
