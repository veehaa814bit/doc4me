# Control protocol

Start the app with a control port: `doc4me --control 7981` (or `DOC4ME_CONTROL_PORT=7981`).
It listens on `127.0.0.1` only. Send one JSON object per line, with the window's key (see
[Keys](#keys)); each gets one reply line:

```json
{"id": 1, "key": "…", "method": "engine.execute", "params": {"command": "text.insert", "params": {"text": "Hello"}}}
{"id": 1, "ok": true, "result": {"anchor": {...}, "focus": {...}}}
```

Errors come back as `{"id": …, "ok": false, "error": "message"}`. A failed command leaves the
document unchanged. A line that isn't valid JSON gets one error reply, then the server closes the
connection (so an HTTP request sent to the port can't run a command); reconnect to continue.

## Keys

Any local program (and possibly a web page) can reach a loopback port, so every request needs the
window's key. Once the port is bound, the app writes a random key (256 bits, as hex) to
`<settings>/control-key.<instance>` and removes the file when the window closes; a new start
writes a new key. `<settings>` is the folder that holds the preferences: on Linux
`$XDG_CONFIG_HOME/doc4me` (by default `~/.config/doc4me`), on macOS
`~/Library/Application Support/Doc4Me`, on Windows `%APPDATA%\Doc4Me`. `<instance>` is the
Flatpak instance id inside Flatpak, and `local-<port>` otherwise. On Unix the file has mode 0600.

```sh
cat ~/.config/doc4me/control-key.local-7981   # Linux, outside Flatpak, port 7981
```

- Send the key as top-level `"key"` with every request, or once per connection with
  `{"method": "auth", "key": "…"}` (reply `{"ok": true, "result": {}}`); later requests on that
  connection may leave `key` out. Only `auth` reads `params.key`; for other methods `params.key`
  is an ordinary parameter (`ui.key {"key": "Enter"}` presses Enter).
- The key is checked on every request. A missing or wrong key gets
  `{"ok": false, "error": "unauthorized"}`, and the app closes the connection.
- A line over 1 MiB gets `{"ok": false, "error": "line too long"}`, and the app closes the
  connection.
- A connection that sends no authorised request within 30 s of being accepted is closed. That is
  one limit: blank lines and bad JSON do not extend it. After an authorised request the
  connection may stay idle.

`doc4me-cli mcp --connect` takes the key from `DOC4ME_CONTROL_KEY`, or else from the key
file for the port it connects to, and reads it again on every new connection (the app may have
restarted). It sends the key only to loopback addresses (`127.0.0.0/8`, `::1`, `localhost`). For
any other host it sends no key, says so, and the app refuses its requests: to drive an app on
another machine, forward its port to `127.0.0.1` (for example `ssh -L 7981:127.0.0.1:7981 host`)
and set `DOC4ME_CONTROL_KEY` to that app's key.

## Methods

| Method | Params | Result |
|---|---|---|
| `engine.execute` | `command`, `params`, `doc?` | the command's result (any id from `engine.commands`, including UI commands `ui.tab`, `ui.dialog`, `ui.backstage`, `ui.zotero.*` (see `docs/zotero.md`), `ui.language` (`{"value": "auto"|"en"|"zh-hans"|"zh-hant"|"ja"|"pt-br"|"es"|"uk"|"sr"|"sr-latn"|"et"|"tr"|"ru"|"pl"|"de"|"it"|"cs"|"hu"|"fr"}`), `ui.theme` (`{"value": "system"|"light"|"dark"}`; `system` follows the OS appearance, light when it reports none), `ui.interfaceSize` (`{"percent": 80–200}`, clamped; no value reads it; scales the interface on top of the system display scale, document zoom stays `view.zoom`), `ui.animations` (`{"value": "system"|"on"|"off"}`; no value reads it; `system` follows the system's animation setting, which the desktop app reads on Windows, macOS, Linux and the BSDs and the web app from `prefers-reduced-motion`, and means on where the system doesn't say; the result's `enabled` is what the setting comes to and `system` what the system reports, `null` when it doesn't say), `ui.fileBrowser` (desktop: `{"purpose": "document"|"object"|"picture"|"model3d"|"recipients"|"save"|"export"}` opens Doc4Me's own file browser, for when the system file dialog doesn't show up, #576, and takes over what that dialog was for; `document` opens the file, `object` inserts it as Insert › Object does; `export` offers File › Export's formats as its types), `ui.caretAnimation` (`{"value": true|false}`; no value reads it; off, the caret jumps and blinks on and off instead of gliding and fading)…) |
| `engine.commands` | `search?` | every command, or those whose id, label or location has every word of `search`: id, label, location, shortcut, params, enabled |
| `document.inspect` | `text?`, `doc?` | blocks (text, style, runs, lists, tables), parts, sections, selection, pages |
| `ui.inspect` | — | UI state, view, dialog, `dialogs` (the open dialog: `id`, `parent`, `key`, `fields`), `document` (the active document's id), `documents` (`id`, `title`, `path`, `dirty`, `active`), `windows` (`current` and `all`: `window`, `document`, `active`), `status` (the status bar's last message), window size, page rects on screen, caret, comment balloons (`balloons`: id + screen rect; `balloon`: the selected one), perf (`frameMs`, `renderMs`, `layoutMs`, `frames`: the frames laid out since the start, and `keyFrameMs`, `keyFrames`: how long the app took over the last frame that read a key or typed text, from the frame's start to its drawing done, and how many such frames there have been; `frameCpuMs`, the same for the last frame) |
| `ui.click` | a [target](#targets), `button?` (`left`, `right`, `middle`), `count?` (1–3), `hold?`, modifiers | real pointer input there; `hold: true` keeps the button down until `ui.release`. With a control's `id` or `label` alone (no `count`, `hold` or modifiers) the control's own action, as a screen reader gives it, which reaches a control scrolled out of sight too |
| `ui.clickText` | `page` (0-based), `x`, `y` (points from the page's top-left), `count?` | click inside a page |
| `ui.move` | a target, `rest?` (0–10 seconds) | pointer move; `rest` holds the reply that long (for a tooltip); with a button held, a drag you can screenshot halfway |
| `ui.drag` | `from`, `to` (each a target) or `x`, `y`, `toX`, `toY`; `button?`, `steps?` (1–200, default 8), modifiers | pointer drag |
| `ui.press` / `ui.release` | a target, `button?`, modifiers; `ui.release` also `key?` | a button down / up there. `ui.release` without a target lets go where the pointer is, and without `button` or `key` of everything `hold` and `ui.press` keep down |
| `ui.key` | `key` (`B`, `Enter`, `Left`…), `hold?`, `shift?`, `alt?`, `cmd?` | key press through egui (shortcuts apply); `hold: true` keeps the key down until `ui.release` |
| `ui.type` / `ui.text` | `text` | typed text through egui |
| `ui.ime` | `preedit` with `cursor?` (`[start, end]` in its characters), or `commit` | input-method composition: the text being composed, or the text it commits |
| `ui.wheel` / `ui.scroll` | `dy`, `dx?`, a target (default: the middle of the document area), `unit?` (`points` or `lines`) | a mouse-wheel turn there; positive `dy` moves the content down (scrolls up) |
| `ui.touch` | `phase` (`start`, `move`, `end`, `cancel`), `x`, `y`, `id?` (finger, default 0), `force?` (0–1) | a finger on a touchscreen: the touch event, and for the first finger down the pointer events the desktop app makes of it |
| `ui.drop` | `paths`, `hover_only?`, a target | files dropped on the window, as from a file manager; `hover_only` holds them over it until the next `ui.drop` (desktop) |
| `ui.focus` | a control's `id`, `label` or `control`; or nothing | gives that control the keyboard; without one, brings the window to the front and the keyboard to the page |
| `ui.accessTree` | — | the active window's accessibility tree: `nodes` (`id`, `role`, `name`, `value`, `number`, `checked`, `disabled`, `rect` as left, top, width, height, `children`), `focus` and `root` |
| `ui.dialog.inspect` | `dialog?` | the open dialog's `fields` (`field`, `id`, `role`, `value`, `enabled`) and `buttons` |
| `ui.dialog.set` | `dialog?`, `field` and `value`, or `fields` (`[{"field", "value"}]`, all or none) | sets the dialog's fields; the result has the value each holds afterwards |
| `ui.dialog.confirm` | `dialog?`, `choice?` (a button's name) | answers OK (Enter), or presses that button: `closed`, `dialog` (the one open now), `status` |
| `ui.dialog.cancel` | `dialog?` | closes the dialog, as Escape does |
| `ui.closeWindow` | `window?` (from `ui.inspect`'s `windows`; default the active one) | the window's close button: unsaved work brings up the Save prompt. `requested` is false while a Save prompt is already open (`reason` says so) |
| `ui.clipboard` | `text?`, `html?`, `rtf?`, `png?` (base64) | puts those on the clipboard; `offered` lists the ones this system's clipboard took (Linux: text and HTML; macOS: also RTF; Windows: all) |
| `ui.replayAt` | `at` (0–1) | holds Ink Replay at that fraction of its length, while Ink Replay is on (`draw.replay`) |
| `ui.screenshot` | `path?`, `region?` (`[x0, y0, x1, y1]` in points) | PNG of the window, or of that part: written to `path`, or without one returned as base64 `png` in the reply, with `mime` and `pixels_per_point`. Only the first document window can be captured: with another one active it is an error |
| `ui.render` | `path?`, `page?` (1-based), `scale?`, `doc?` | PNG of a page, rendered by the engine: written to `path`, or without one returned as base64 `png` in the reply (never a fixed name in the shared temporary folder) |
| `ui.parity` | — | feature-catalog parity |
| `ui.resize` | `width`, `height` | the window content's size in points |
| `app.quit` / `ui.quit` | `force?` | quits (see Unsaved work) |

Any other method name is treated as a command id: `{"method": "format.bold"}` works.

### Targets

A target is a point or a control:

- `x`, `y`: window points; with `"coordinates": "document"` points of page `page` (0-based, default 0).
- `id`: a node of `ui.accessTree` (a number, or the number as text for JSON readers that round it).
- `label`: the control with that name, in English or the interface's language. The case, and a `:` or
  `…` at the end, don't count. Several controls of that name are an error that lists them.
- `control`: `{"name", "role"?, "within"?, "index"?}` picks among several: `role` as the tree gives it,
  `within` the name of something around it, `index` from 0. The pointer goes to the control's middle,
  moved by `x`, `y`.

### Replies and order

Input methods (`ui.click`, `ui.key`, `ui.type`, `ui.dialog.*`…) reply once the window has drawn what
they did, so a request sent after the reply sees it. Requests sent without waiting run one after the
other in the same way. All of them go to the active document window, the first one or not.

### Dialogs

Open one with `ui.dialog {"name": …}` through `engine.execute`. `dialog` is the `id` in `ui.inspect`'s
`dialogs` or `"top"`, and may be left out. A field goes by the name `ui.dialog.inspect` gives it: its
own, or the text beside or above its box. Of several of one name take `Name#1`, `Name#2`….
Check boxes take `true` or `false`, options and tabs `true`, number boxes a number, lists the name of a
choice, other boxes text. The values go in as input, so the dialog checks them as it does a person's;
if one can't be given, the ones before it are put back and nothing has changed.

```json
{"id": 1, "method": "engine.execute", "params": {"command": "ui.dialog", "params": {"name": "paragraph"}}}
{"id": 2, "method": "ui.dialog.set", "params": {"fields": [{"field": "Alignment", "value": "Center"}, {"field": "Before", "value": 12}]}}
{"id": 3, "method": "ui.dialog.confirm", "params": {}}
```

**One document of several.** `engine.execute`, `document.inspect` and `ui.render` take `doc`, the id of an
open document, next to their other params. The command runs on that document and the active one stays
active. `ui.*` commands work on the window, so with another document's id they are an error.

**Several documents.** The app keeps every document you open until it is closed, and commands work on the active one, which its window shows. `file.new`, `file.open`, Finish & Merge, Envelopes, Labels and the other commands that make a document open it beside the others and make it active; `view.switchWindows` lists the open documents, and with `{"id": n}` makes one active; `file.closeDocument` closes one. A file that is open already becomes active instead of opening twice.

**Two documents side by side.** `view.sideBySide` `{"document": id}` shows that open document beside the active one, and `view.newWindow` `{"document": id}` opens it in a window of its own (ids from `view.switchWindows`).

**Several objects.** Size, rotation, fill, outline, effects, picture styles and wrapping change every selected object (`select.addObject`) in one undo step, or the text box the caret is in. `review.restrict` stops protection only with `{"stop": true}`.

**Unsaved work.** A control call never opens the Save Changes prompt, so `file.close` and `file.closeDocument` on a document with unsaved changes (a comment being typed is one), and `file.exit` and `app.quit` while any open document has some, are refused with an error that says so. Save first, or pass `"force": true` (only a real boolean `true` counts; for `engine.execute` put it in `params`) to discard the changes. A clean document needs no `force`.

Positions are `{"story": "body" | {"part": n}, "path": [block, row, cell, block, …], "off": byteOffset}`.
