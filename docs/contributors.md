# Historical credit data

The contributor and model credit tabs and their backing data were removed from the product on
2026-11-30. The source files (`contributors/contributors.json` and `contributors/people.toml`) are
not part of the current tree; earlier versions remain in Git history. Production builds do not
read or compile credit data.

Do not restore the tabs, add another UI entry point for this data, or reconnect the data to the
application.
