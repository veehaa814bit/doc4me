# MCP server

Doc4Me speaks the [Model Context Protocol](https://modelcontextprotocol.io) over stdio, so
Claude and other agents can write and edit documents.

```sh
doc4me-cli mcp                          # the open window while you let agents use it, else a session without one
doc4me-cli mcp --headless               # always a session without a window
doc4me --control 7981 &                 # or, for scripts: an app with a fixed port…
doc4me-cli mcp --connect 127.0.0.1:7981 # …that isn't confined to any folder
```

Claude Code: `claude mcp add doc4me -- doc4me-cli mcp`.

With `--connect`, the bridge sends the app's control key, which it reads from
`DOC4ME_CONTROL_KEY` or from the key file the app writes at start. It sends the key only to
loopback addresses; see [Keys](control-protocol.md#keys).

## Working in the open window

Turn on **File › Options › Agents › Let AI agents use this window**. It is off until you do.
`doc4me-cli mcp` then finds the window by itself, with no port or key in the client's
configuration, and agents can see and use the window as well as its documents.

- **Folders.** Agents open and save files only in the two folders on that page; left empty, both are
  `Doc4Me Agents` in your Documents folder. The limits in
  [Confining file access](#confining-file-access) apply to their commands and to what their clicks
  and keys do. A document you have open yourself can still be read and edited, but not saved outside
  the folders.
- **Only you change these settings.** They have no command, and a click or key an automation client
  sends on that page can turn agents off but not let them in further.
- **Turning it off** closes the port and stops requests at once, also those waiting their turn.
- **When Doc4Me is closed**, the page's choice decides: open Doc4Me (the default), work without a
  window in the same folders, or ask the agent to have it opened. `--when-closed open|headless|ask`
  overrides it. A session that went on without a window stays without one until the client starts
  the server again.
- `--headless`, `--author` and the `--automation-*-root` flags always give a session without a window.
- With more than one Doc4Me running, agents get the one that let them in last.

While it is on, the app listens on a free port of 127.0.0.1 with a new key, both in
`<settings>/agent-window` (mode 0600 on Unix), and removes the file when you turn it off or close
the window. Any program running as you can read that file, so the switch guards against unwanted
connections, not against other software of yours.

## Tracked changes by an agent

Tracked changes and comments are recorded under the session's user name ("Doc4Me User" by
default). Name the agent so reviewers can tell its edits from people's: start the headless server
with `doc4me-cli mcp --author "Claude (copyedit)"`, or run
`file.setAuthor {"name": "Claude (copyedit)"}`. Turn tracking on explicitly with
`review.trackChanges {"value": true}`; without `value` it toggles, which turns tracking *off* in
a document that was saved with it on. `doc4me-cli run` takes `--author` too.

## Confining file access

```sh
doc4me-cli mcp --automation-read-root /work/project --automation-write-root /work/project/out
```

```json
{"mcpServers": {"doc4me": {"command": "/abs/path/target/release/doc4me-cli",
  "args": ["mcp", "--automation-read-root", "/work/project", "--automation-write-root", "/work/project/out"]}}}
```

The two flags (VectorCraft, PhotoCraft and the other Craft apps take the same ones, so one client
config works across the suite) keep the agent to the folders you give it:

- Every file a command reads must lie inside the **read root**: `open_document` and `file.open`,
  `file.newFromTemplate`, `insert.textFromFile` and `insert.object`, `insert.picture` and
  `picture.change` with a `path`, `mailings.recipients` with a `path` (csv, tsv, txt, xlsx, xlsm,
  ods), `review.compare` (`path` and `original`), the templates and documents `tools.updateStyles`,
  `styles.organizer` and `styles.copyFrom` read. The pictures an opened HTML file names are read
  from beside that file, so they are inside the read root too (a link that leads out is not followed).
- Every file a command writes must lie inside the **write root**: `save_document`, `file.save`,
  `file.saveAs`, `file.exportPdf`, `file.exportPng`, `file.exportJpeg`, `file.printPdf`, `file.saveTemplate`, and `mailings.finish` with
  a `path`.
- Read and write access are separate. Give the same folder twice for both; a root left out grants
  none of its access (with only `--automation-read-root`, nothing can be written to disk). Without
  either flag nothing changes.
- A path is made absolute against the server's working directory, then its links are followed: a
  file (or folder) link that leads out of a root is outside it. For a file that doesn't exist yet,
  its nearest existing folder's links are followed and the rest must be plain names, so `..` below a
  folder that doesn't exist is refused, as is a link that leads nowhere (writing through it would
  create its target). The result is compared with the root by whole folder names: `/work2/x` is not
  inside `/work`. On Windows case is ignored, UNC paths (`\\server\share\...`) are resolved like
  drive-letter ones, and device names (`CON`, `NUL`, `COM1`...) are refused.
- A refused path is an ordinary tool error the agent can read and correct, for example
  `automation path rejected: outside the write root /work/project/out: /etc/x.docx` or
  `automation filesystem access is not granted: write authority is absent: /work/project/out/x.docx`.
- The roots must be existing folders; a missing one stops the server with an error. Each flag is
  given once (`--flag <dir>` or `--flag=<dir>`).

The flags confine the headless server; `--connect` with them is an error, since the server would
otherwise talk to an app that isn't confined: `doc4me --control` opens a port for scripts, with no
folders. Agents let in from File › Options › Agents are confined to the folders on that page.

What the roots do not cover: commands that take no path (`text.insert`, `execute` of anything that
works on the open document) can still read and change that document, and `get_text` and
`inspect_document` return it. The Zotero commands talk to a local Zotero over a socket, not to files.
Anything that reads or writes a path goes through one place in the engine (`io::open_path_with`,
`io::save_path_with`, `io::read_file`, `io::write_file`); a test keeps command modules from
touching the file system on their own.

The checks hold for every thread of the server process. A path is checked, then opened: another
program that swaps a link in between can still win that race, so the roots keep an agent to the
files it was given rather than guarding against other software on the computer.

## Tools

| Tool | What it does |
|---|---|
| `list_commands` | every command (filter with `query`) — over 600 of them (625 on 2026-10-25) |
| `execute` | run one command: `{command: "insert.table", params: {rows: 3, cols: 4}}` |
| `insert_table` | a table filled from `values` in one call (`header`, `style` optional) |
| `batch` | run several commands in order |
| `new_document` | blank, sample, letter, resume, report; opens beside the open documents (`view.switchWindows` lists them, `file.closeDocument` closes one) |
| `open_document` / `save_document` | docx, doc (open only), odt, rtf, html, md, tex, txt, json; save also pdf, png |
| `type_text` | type at the caret (`paragraphs: true` splits lines into paragraphs) |
| `select_text` | select the n-th occurrence of some text |
| `get_text` / `inspect_document` | read the document back (verify without screenshots) |
| `render_page` | a page as PNG |
| `list_documents` | the open documents; give an `id` as `doc` to `execute`, `insert_table`, `batch`, `save_document`, `type_text`, `select_text`, `get_text`, `inspect_document` or `render_page` to work on one in the background |
| `agent_folders` | the folders file access is confined to (`null`: none) |
| `parity` | feature coverage |
| `screenshot`, `click` (by `label`, `id` or `x`, `y`), `key`, `ui_inspect`, `access_tree`, `dialog` (`inspect`, `set`, `confirm`, `cancel`) | app only (`--connect`) |

Resources: `doc4me://document` (inspect) and `doc4me://commands`.

The acceptance test `crates/mcp/src/tests.rs` writes a formatted document using MCP only.
