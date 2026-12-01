# Starting a research tour

The client writes the claim, the quotes, and the narration. The machine maps the pages, stores the loci, and drives the glass. This card is the call. The daemon sources, the mapper, and the page HTML stay closed. Fetching a URL to pre-check a quote, and reading the server to learn the socket, are the costs this card removes.

## How a person starts it

Three doors reach the same walk. The cloud model is one of them. A citations file you write yourself is another. The browser popup is the third. In each case the daemon is already up, the voice environment was in the shell that started it, and `tour-drive` is the process you leave running.

On this checkout the command is `node dist/cli.js`. The `presence` shim is not the binary these commands go through.

The shell that starts the daemon exports `PRESENCE_PIPER_MODEL`, `PRESENCE_RHUBARB_BIN`, `WAYLAND_DISPLAY`, and `XDG_RUNTIME_DIR`. The process copies that environment once. A later export does not reach it. Rhubarb's `res/` directory sits beside the rhubarb binary. `DISPLAY` belongs to the shell that runs `tour-drive`, because that process is what opens the browser.

Spawn a presence when none owns the body. Pass that id to `tour-drive`. Yellow is skip, green is accept, red is deny.

### With a frontier model

Connect the agent once: `node dist/cli.js setup grok`, `setup claude`, or `setup codex`. The agent then speaks MCP on stdio. In the conversation, ask it to show the citations for the claim. It follows the card below: `showCitations`, then `tour-start`, then `tour-drive`. Omit `mode` and `pace` for the narrated check. Pass `select` and `wait` when you will tap the register.

The reply you want is `projectId` and `state` `awaitingStart`. The window is still closed. `tour-start` confirms. `tour-drive` opens the parked page, tints the quote, and speaks. If the model stops at `awaitingStart`, run those two commands yourself.

The presence does not call the cloud. The model in the conversation does. When that model is quiet, the citations file below is the same walk.

### With the citations in your hands

Write the citations the card describes. One citation per quote, the same claim on every row, public `http` or `https` URLs. A local path is refused. The file may be a bare array, or an object with `citations`, `mode`, and `pace`. Save it, then:

```bash
node dist/cli.js show-citations /path/to/citations.json
node dist/cli.js tour-start <projectId>
node dist/cli.js spawn
node dist/cli.js tour-drive <projectId> --presence <id>
```

`show-citations` prints `awaitingStart` and stops. It does not open a window. A reply of `{ projectId, pending }` with no `state` means the map budget ended first. Poll `queryProject` until none of the sources are `pending`, then `selectLoci` and `startProjectTour`, as the card says further down.

This path uses no model. `llama-server` can stay down.

### With the browser

The popup sends the tabs you check, and an assertion phrase when you type one.

1. The daemon is up.
2. The local model is the completion endpoint. `llama-server` listening on `127.0.0.1:8080` is that endpoint when you export, in the shell that runs the sidecar:

```bash
export PRESENCE_LFM3_ENDPOINT=http://127.0.0.1:8080
export PRESENCE_LFM3_MODEL=<an id that GET /v1/models lists>
node dist/cli.js sidecar listen
```

`listen` stays in the foreground and binds `sidecar-jobs.sock`. `node dist/cli.js doctor` reports whether the endpoint answers and whether the model id is in the list. With `PRESENCE_LFM3_ENDPOINT` unset, `listen` prints `sidecar: endpoint unset` and returns.

3. `node dist/cli.js bridge-install` writes the native-messaging host for each Chromium config directory already on the machine, and for Firefox when `~/.mozilla` exists. Load the unpacked extension from `extension/`. The host the browser launches is `bridge`. You do not start `bridge` yourself.
4. Open the popup. Check the `http` or `https` tabs. Type the assertion, or leave the field empty. Send.

A phrase is the one ask, and the popup then reads `Writing a directed knowledge base`. An empty field stores no ask, and the popup reads `Writing a knowledge base`. `Still mapping` means the pages are not in yet. `Sidecar is not running` means `listen` is down, and the reply can still carry the `projectId`. `Presence is not running` means the daemon socket is down.

The line in the popup says the tour waits for `tour-start`. Send stores the project and asks the sidecar to compile. The compile reply is a list of spans the host holds. The driver walks loci that are already stored. The citations file is the start that stores them and leaves the project at `awaitingStart`. After a plugin capture, `tour-start` confirms a tour of the loci that project already has.

### What those sidecar commands do

`sidecar listen` answers one compile line at a time on `sidecar-jobs.sock`. The browser host is the writer. The daemon does not bind that socket.

`sidecar` with one JSON job exits when the job is done.

| Job | What it does |
|---|---|
| `{ "op": "draft", "text": "…" }` | One completion against `PRESENCE_LFM3_ENDPOINT`. The model's JSON object is mapped onto `sidecar.sock`. |
| `{ "op": "map", "model": { … } }` | The object in `model` is already formed. There is no completion. The same mapping writes `sidecar.sock`. |
| `{ "op": "judge", "query": "…", "span": "…" }` | One completion. Stdout is a stance. No project is created. |

A `draftProject` of public URLs becomes `createProject` on the sidecar socket. The daemon stores that project as a draft. A draft waits for `confirmProject` on `command.sock` before its pages are fetched. The CLI has no confirm subcommand. `op: map` does not read `llama-server`, so a server you started for that job stays idle. A `path` inside `draftProject` is dropped. The lines that remain are URLs.

The walk that opens the window is `show-citations`, then `tour-start`, then `tour-drive`.

### A file on this machine

```bash
node dist/cli.js docmap build --kind file|html|pdf --path <file>
```

The reply is a doc key. The index does not open the file and does not start a tour. `ask --presence <id> --doc <docKey>` then takes a sentence, asks you to confirm the mode, and opens one task on the glass. That task is the session list. The project tour is the walk above.

A directory becomes project sources from the user command socket, as `dir` plus `grantedRoots` on `createProject`. There is no `presence` subcommand for that submission. `show-citations` refuses a path.

## What you send

One citation per quote:

- `url`, a public `http` or `https` address. A local path is refused.
- `claim`, the sentence under test, at most 500 characters. Use the same claim on every citation. The project title is that claim, cut at 200 characters.
- `quote`, a short span that already occurs in the page text, at most 500 characters. One sentence or one verse, short enough to sit inside one mapped passage. A passage is at most 2000 characters, and a page keeps at most 2000 of them.
- `narration`, one or two sentences on why that quote bears on the claim. Intake cuts the line at 300 characters.

A second quote from the same page is another citation with the same URL.

## The call

1. The daemon socket is up before the call. When the user has asked for the tour and the socket is down, start the daemon with the voice environment already exported. The process copies that environment once, at start. When the socket is up, leave the process. Do not rebuild it, and do not restart it to pick up a newer tree.
2. `showCitations` takes the citations. Omit `mode` and `pace` for the narrated check. Those defaults are `explain` and `flow`. When the user will tap the register, pass `select` and `wait`. When that tool is not on the connected server, the same object goes to `node dist/cli.js show-citations`. The JSON is the argument, a file path, or stdin. A bare array is the citation list. `mode` and `pace` are fields on the object. Omit them for the narrated check.
3. That call creates the project, waits for the map, selects loci for ask `ak-1`, and starts the tour. The reply carries `projectId` and `state` `awaitingStart`. It does not open a window and it does not confirm.
4. `presence tour-start <projectId>` confirms on the command socket. The state becomes `active`.
5. Spawn a presence when none owns the body. `presence tour-drive <projectId> --presence <id>` opens the parked page, tints the quote, and speaks the narration. Leave that process running. The user stops it. Stopping it brings the marks down.

On this checkout the command is `node dist/cli.js`, for `daemon`, `show-citations`, `tour-start`, `spawn`, and `tour-drive`. The `presence` shim is not the binary those commands go through.

`show-citations` calls `showCitations` and stops when the reply is `awaitingStart`. It does not send `confirmTour`. Leave `createProject`, `queryProject`, `selectLoci`, and `startProjectTour` to that command.

One ask is enough when every source carries its own quote. `ak-1` is that ask.

A reply of `{ projectId, pending }` with no `state` means the map budget ended first. The budget is 20 seconds for each source that was pending on the first read. The command prints that object and stops. Poll `queryProject` until none are `pending`, then `selectLoci` and `startProjectTour`. The pages are already being fetched. A second fetch from the client does not help.

## What comes back on the glass

The glass paints every locus of the document in the viewer that the reading finds. A document is the address of the open row. A quoted citation is still stored as one row and one locus, and several rows may name one address. The back arrow and the forward arrow step one source, which is the next quote. The first source has no back arrow. The last source has no forward arrow. The arrows follow the ends of the scroll.

Sending the quotes is the frontier citation walk. Leaving `quote` and `claim` off is a different walk: up to five passages per source that share a word with the ask. On a page that also carries commentary, the commentary outranks a short verse. With quotes in hand, send the quotes.

An exact hit stores the quote you sent and your narration. `matchKind` `exact` is that hit. A quote the page does not contain becomes one near locus, and the narration becomes "I couldn't find the quoted words. The closest passage is this one."

## While the tour is up

Yellow is skip, green is accept, red is deny. The user's hands write those rows. In `select` and `wait`, the narration is spoken once and the tour waits. A green or a red leaves for the next phrase after a short beat. Their scroll moves the mark and does not advance the phrase. Re-read `queryProject` when you need the register.

The driver is the process that watches the glass. A find line in its log is that process working. Leave it. Do not open the locator, the daemon log, or `queryTask` to supervise a find that is still in progress.

Export to BibTeX, CSV, or HTML is a later call. This start does not write those files.

Pass `again` only when the tour should, after the list, continue over skips still on the glass. Omit `again` and the tour ends with the list. The marks stay until the driver stops, the task is dismissed, or the tour window closes.

## Leave closed

The daemon sources, `src/locate`, the passage files, and a fresh download of the URL. The quote is a sentence you already hold. The map, the match, and the tint belong to the running tour.
