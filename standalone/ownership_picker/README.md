# Ownership editor (Linux)

From the directory whose regular files you want to manage, run:

```sh
tetelestui /path/to/ownership_picker.json
```

Only `ownership_picker.json` is required. It scans, switches screens, selects files and applies ownership changes in one Tetelestui session. `run.sh` is optional developer convenience; it only invokes the schema, optionally using `TETELESTUI_BIN` to select a development executable. There is no shell-based data preparation or handoff. The older `01_user_group.json` and `02_paths.json` are obsolete and should not be distributed.

The first screen makes two separate calls: one lists immediate regular files, and one lists the current directory and its ancestor directories (not their other contents). Their results are combined inside the schema to obtain distinct owners and groups. Choose user/group or **Don't change**, and toggle recursive scanning with `*`. Enter switches to a separate scanning screen showing the number of inspected entries, then opens the selection table only when files need changing. The form and table show their keyboard legends at the top; each choice width follows its longest available label. An empty or failed scan displays an OK message and waits for acknowledgement (Enter, clicking OK or Escape), then quits silently without modifying files. Hidden files are included; symbolic links are not traversed. A scan with errors or a limit reached does not enable confirmation. The scan is bounded to 100,000 matching entries by default.

Space toggles and advances, `A/a` select all/visible, `I/i` invert all/visible, Ctrl+Space starts or completes an inclusive range, and arrows/PgUp/PgDn move the lead. Left/right scroll overflowing file paths. Escape exits before confirmation without changing target files. Enter confirms selected paths and starts native ownership changes. Escape during this confirmed operation requests cancellation of remaining work, not rollback of completed changes. The schema declares `$fs.chown` in `app.permissions`; normal OS permissions apply, with no automatic sudo. A null UID or GID preserves the existing attribute without extra per-file ownership lookups. Selection and operation results remain in `state.widgets.picker`. On success the application quits without returning JSON. An unsuccessful confirmed operation remains on the selection screen and reports the failure on the existing legend line.
