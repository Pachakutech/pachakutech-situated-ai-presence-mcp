# Presence as a plugin

Not started. Base is `master` at `dc9a7ae`, package `@pachakutech/presence-mcp` `0.9.4`. Updated 27 December 2026. The person installs the runtime from npm. The Grok plugin is the listing that calls it, and prompts for that install when `presence` is missing. Once the runtime is installed, the server may start the daemon. The launch quotes a platform roadmap. Linux and Mac share that one package. The Mac binary joins it after the ritual in [`presence_on_mac.md`](presence_on_mac.md).

Grok loads a plugin as one folder: a skill, a `.mcp.json`, and an optional `plugin.json`. Install is `grok plugin marketplace add` and then `grok plugin install <name> --trust`. Until the folder is trusted, the skill and the server stay inactive. A marketplace copies files. It does not install Node, Vulkan, a Wayland compositor, Piper, or Rhubarb. The guide says a helper binary still has to be delivered separately.

This package is already that shape, one version behind the loader. `plugin.json` is named `pachakutech-presence` at version `0.1.0`. The server file is `mcp.json`, and Grok reads `.mcp.json`. `presence setup grok` is the older door: it runs `grok mcp add presence -- presence mcp` and copies `skills/presence/` into `~/.grok/skills/presence`. Claude and Codex have the same setup commands. The nineteen tools stay the contract. A plugin adds no tool.

The body is the MakeHuman proxy already staged beside the binary: the rigged GLB, the splatbind, and `avatar_manifest.json`. The ELF at `native/linux-x64/presence-daemon` is gitignored. A clone of the repository has the mesh and does not have the daemon. `presence doctor` is the hardware list: Linux x86_64, Node 18 or newer, the bundled binary, `WAYLAND_DISPLAY`, and `/dev/dri/renderD128`. A webcam is only for the camera. The page reader starts with the daemon. `screen_text::spawn` always runs `tesseract --psm 3` on the whole frame. `PRESENCE_SCREEN_TEXT` is a name in the Jetson plan, and the desktop binary does not read it.

## Goal

A person installs the runtime once. The plugin calls that runtime. When `presence` is missing, the model asks the person to install it and stops. When the runtime is installed and the socket is down, the first spawn starts the daemon on a machine the gate accepts, with the reader off unless that person asked for it. Grok is the first loader. Claude can use the same folder. Codex keeps `presence setup codex` until it grows the same loader. Any of those agents, and a frontier model already in the browser through the extension, share that one runtime and the MakeHuman proxy. The announcement at launch quotes the roadmap: this desktop is available, and the other machines are named as planned.

## Decisions that bind

1. **The npm package is the program. The plugin is the door.** `.mcp.json` runs `presence mcp`, the bin from `@pachakutech/presence-mcp`. It does not run `${GROK_PLUGIN_ROOT}/dist/index.js`. A git install of this repository has no ELF, so a plugin-root server would start a process that cannot find its daemon. `presence` has to be on `PATH` from the npm install. When it is missing, the skill still loads, and the model repeats the install prompt in decision 12 and stops. The model does not run npm, apt, or cargo, and the repository is not built as a side effect. A door script under the plugin root is in only if a local `grok plugin install` shows that `${GROK_PLUGIN_ROOT}` expands inside `.mcp.json`. Until that check, the command stays `presence` and `mcp`, and the skill sentence is the prompt.

2. **One version.** `plugin.json` `version` is the `package.json` version. Today that is `0.9.4`. They move together.

3. **The marketplace is this repository.** `.grok-plugin/marketplace.json` lists one plugin whose source is `.`. `grok plugin validate` is the check. This epic does not publish to a second catalog and does not ask xAI to host the plugin.

4. **The hardware gate is the doctor rows the body needs.** Linux, `x64`, `WAYLAND_DISPLAY` set, `/dev/dri/renderD128` readable, and the bundled binary present. Node is the process that is already running. The webcam row stays a warning. A machine outside that gate gets the doctor lines and no daemon. Linux `arm64` and `darwin` are named in the prompt and in doctor, and the bundled `linux-x64` ELF is not started there. Android, iOS, a Linux phone image, and a compositor without `zwlr_layer_shell_v1` stay named on the roadmap. The homes of those binaries stay [`migration_to_mobile_and_mac.md`](migration_to_mobile_and_mac.md) and [`greet_the_jetsons.md`](greet_the_jetsons.md). `package.json` `cpu` stays `["x64"]`.

5. **The reader is optional, and the plugin's daemon leaves it off.** `PRESENCE_SCREEN_TEXT=off` does not start the page-reader thread. Unset, empty, and `tesseract` keep today's reader. Any other string keeps today's reader too, so the Jetson plan's `trt` and `vpi` spellings still fall through to Tesseract until that plan lands. `off` is the one new spelling, and [`greet_the_jetsons.md`](greet_the_jetsons.md) must treat it as off when it grows the same variable. Heat, the seat, the marks, and speech stay up. A locate or a highlight that needs words returns the off state and does not open a browser, Evince, or a second tesseract. `queryScreenText` stays the same columns, empty, with the off state visible on the reply.

6. **A daemon the server starts inherits `off` only when the variable is unset.** An already running daemon is left alone, reader and all. The server does not restart it and does not rewrite its environment. A person who exported `PRESENCE_SCREEN_TEXT=tesseract` before the server starts the daemon gets the reader.

7. **Installing the runtime and starting the daemon are two steps, and both belong.** The person installs `@pachakutech/presence-mcp`. That is the prompt when `presence` is missing. Once that bin is on `PATH`, the socket is down, and the gate in decision 4 passes, the first `spawnPresence` runs the same start as `presence daemon start`, with the environment of the MCP process plus decision 6. A failed gate returns the doctor lines and the roadmap sentence for that machine, and does not exec. The server does not start the daemon at import, does not start Chromium, and does not fall through to `notify-send` for that spawn. `presence daemon start` from a shell is unchanged. The browser extension is the other door onto this same runtime: its popup says `Presence is not running` and the extension does not start the daemon, because that door is a toolbar in another process. This door is the MCP server the person trusted, and `spawnPresence` is the request for the body, so the start stays here after the install.

8. **The person supplies the voice.** Piper, the `.onnx`, and Rhubarb are the split in [`speech_packaging.md`](speech_packaging.md). This epic does not vendor them, and it does not ask the model to find them or install them. A frontier model is usually in the browser. That browser already reaches this runtime through the extension, and the voice files stay on the machine with the person. The daemon still reads `PRESENCE_PIPER_MODEL`, `PRESENCE_RHUBARB_BIN`, and `PATH` once, at its start. The skill says a missing voice accepts the line and does not speak, and the model does not go looking for an `.onnx`.

9. **The body is the MakeHuman proxy.** Every model gets that one figure. The tool list does not gain joint names, a GLB argument, or a skeleton field. A second file is `PRESENCE_AVATAR_MANIFEST`, and it is in only when it is the same kind of export the loader already skins: the jaw joint is on the skin, and a manifest that says `local_gaussian` has clips `Breathe` and `Point`. `ace_omniverse` keeps the AO4 rule and loads the desktop manifest. An ACE USD stays the stage payload in [`../ace-avatar.md`](../ace-avatar.md). A catalog of further MakeHuman exports is a later asset ticket.

10. **One skill text.** `skills/presence/SKILL.md` is what the plugin loads and what `presence setup grok`, `setup claude`, and `setup codex` copy. It names the body, the voice, the hardware gate, the quiet reader, the install prompt, and the roadmap. It carries no path from a development machine. A user skill of the same name still outranks it for the bare name. The plugin skill stays available under the plugin's qualified name.

11. **No new MCP surface.** Nineteen tools. `spawnPresence` gains no field. The agent still does not receive joints. The install prompt and the roadmap sentence are text in the skill and in a tool error. They are not a twentieth tool.

12. **One install prompt.** When the presence tools are not connected, the model says this and stops: `Presence runtime is not installed. Install it with npm install -g @pachakutech/presence-mcp, then start it with presence daemon start. Piper and Rhubarb on this Linux desktop are yours to supply: PRESENCE_PIPER_MODEL and PRESENCE_RHUBARB_BIN. For this platform, start with PRESENCE_SCREEN_TEXT=off unless you want the page reader. Which machines can run it is docs/plugin-roadmap.md.` The same words are what a tool error carries if a later door script answers in place of a missing bin. The model does not run npm, and does not fetch a voice. When npm refuses the install because `os` or `cpu` does not include that machine, the model quotes the roadmap instead of offering a second package.

13. **One program, two doors, no second distribution.** Grok's term is a plugin, delivered from a marketplace. The guide's line is: marketplaces distribute skills, commands, agents, hooks, and MCP server configurations, and they do not install a program onto a machine. ChatGPT's "plugin" and Perplexity's "connector" are this listing. There is no Grok term "connector" in the guide. The program is the npm package on both Linux and Mac. A Grok-scoped installer that fetches a different build per platform is not a second strategy, and this epic does not add one. Homebrew, a Mac App Store build, and a Grok-only tarball stay out.

## How a person gets it

The plugin folder is the same on every platform. It holds `plugin.json`, `.mcp.json`, and `skills/presence/SKILL.md`. It does not hold the daemon. `grok plugin install` copies that folder. `npm install -g @pachakutech/presence-mcp` is the install of the program, and npm's `os` and `cpu` fields choose whether that machine may install it. Today those fields are `linux` and `x64`, so a Mac `npm install` is refused, and the prompt points at the roadmap. After M5 in [`presence_on_mac.md`](presence_on_mac.md), the same package name gains `darwin` and the arch that passed the ritual, and the tarball contains `native/darwin-arm64` or `native/darwin-x64` beside `native/linux-x64`. One name, one registry. The binary inside is what differs.

Two orders reach the same server. They must not both register it.

| The person starts from | What they run | What they get |
| --- | --- | --- |
| Inside Grok | `grok plugin marketplace add` for this repository, then `grok plugin install pachakutech-presence --trust` | The skill and `.mcp.json`. The command is `presence mcp`. Until npm has put `presence` on `PATH`, the model repeats decision 12 and stops. |
| The npm package | `npm install -g @pachakutech/presence-mcp`, then `presence setup grok` | `grok mcp add presence -- presence mcp`, and a copy of the skill in `~/.grok/skills/presence`. PG1.3 keeps this from adding a second server beside the plugin. |

`presence setup claude` and `presence setup codex` stay the same post-install registration for those CLIs. They are not a third distribution. A helper script inside the plugin may print the npm command. It may not run npm, cargo, or a download. Node is already required, because `presence mcp` is the Node bin in that package. A machine without Node is outside this listing.

### The install card

This is the browser bridge's relationship, on Grok's door. The extension is installed apart from the runtime, shows the person what is missing, and does not install the daemon. The plugin does the same job in words. Grok adds it from this repository. The skill then tells the person what to install and gives the links. It does not run an installer. An automatic install is the wrong shape for two reasons the person already named: the terms under which Grok loads a plugin, and the Linux debug voice, where Piper and Rhubarb are programs the person supplies. The marketplace guide says the same thing in its own words: a marketplace does not install a program onto a machine.

The card, in the skill, is these steps and these links:

1. Install Node 18 or newer, if `node` is missing. Link the Node release page, `https://nodejs.org/`.
2. `npm install -g @pachakutech/presence-mcp`. Link the package, `https://www.npmjs.com/package/@pachakutech/presence-mcp`, and the install section of `https://github.com/Pachakutech/pachakutech-situated-ai-presence-mcp`.
3. On Linux, for the debug voice, the person supplies Piper and Rhubarb and exports `PRESENCE_PIPER_MODEL` and `PRESENCE_RHUBARB_BIN` before `presence daemon start`. Link `https://github.com/rhasspy/piper` and `https://github.com/DanielSWolf/rhubarb-lip-sync`. On a Mac the voice is `AVSpeechSynthesizer`, so those two links stay off that card.
4. Which machines can run it: `docs/plugin-roadmap.md` in the repository. When npm refuses the platform, this is the page the model quotes.

The model repeats the card and stops. It does not run npm, and it does not fetch a voice.

### The other MCP directories

One npm package serves these listings too. None of them host the daemon, and none of them get a second build. The official registry at `registry.modelcontextprotocol.io` stores a `server.json` that points at `https://registry.npmjs.org` and the package `@pachakutech/presence-mcp`. That is the same registry the GitHub MCP registry publishes into. A pull request to `modelcontextprotocol/servers` is a different list, the reference servers, and this project does not ask to join it.

The record says the server is local stdio. The run line is `npx -y @pachakutech/presence-mcp mcp`, which is the package bin plus the `mcp` argument, or `presence mcp` after a global install. A `remotes` URL is the wrong shape: the body has to run on the person's machine, beside their display. `websiteUrl` points at the install section of the repository and at `docs/plugin-roadmap.md`, because the install is the npm package plus the runtime the card already names. The description says Linux x86_64 Wayland is the available platform, and names the roadmap for the rest. The publisher proves the namespace (`io.github.Pachakutech/...`, or `com.pachakutech/...` if the domain is proved) and proves they own the npm package. `mcp-publisher publish` is the submit. There is no fee on that registry.

The directories that read that record, and the two that still want their own form:

| Directory | What we send | What we do not do |
| --- | --- | --- |
| PulseMCP | Nothing, once the official record exists. They ingest it daily and process weekly. A week later, `hello@pulsemcp.com` can ask for a correction. | A separate package. Their submit page sends publishers to the official registry. |
| Glama | The public GitHub URL, and a root `glama.json` whose `maintainers` are the GitHub accounts that may claim an organization repo. | Deploy Server. Glama would build the repo on its own machine and wrap stdio in a proxy. That process cannot see the person's display. |
| mcp.so | The repository URL, through their submit form. | The paid skip-review. It is optional, and it is not the way in. |
| Smithery | Nothing in this epic. Hosted URLs on `run.tools` and `server.smithery.ai` were switched off on 31 October 2026. What remains wants a remote URL or an MCPB bundle. | A hosted shim, and an MCPB bundle. Both would be a second artifact. |

The words that get the listing found are the `server.json` description, the README install section, and the roadmap. Those are what a directory grades and what its search reads. Writing that record, then linking it from the README and from the Grok marketplace, is the entry. A round of posts aimed at search terms is not.

The Mac port is not a dependency of that record. The registry does not build or run the daemon, and a published `server.json` version is immutable, so the Mac binary arrives later as a new package version with a new record. The record may be published when the version it names is the one on npm, and when its description matches that tarball: Linux x86_64 Wayland available, other platforms named on the roadmap. Waiting for M5 is worthwhile only when the first listing should install on a Mac. A Mac `npm install` of today's package is refused by `os` and `cpu`. The public npm index read on 27 December 2026 showed `0.8.0`. The tree is `0.9.4`. The record names a version that is actually published.

### What it connects with, once the runtime is there

`.mcp.json` starts `presence mcp` on stdio. That process is the binding in [`../architecture.md`](../architecture.md): nineteen tools, one JSON object per call, over `presence.sock`. The browser bridge writes that same socket. The plugin does not grow a twentieth tool and does not open a second channel. The first `spawnPresence`, when the socket is down and the gate passes, may start the daemon the way `presence daemon start` does. That start is the runtime they already installed. It is not the installer the card refused to be.

## PG0 — The repo is the marketplace

### Goal

`plugin.json` matches `0.9.4`, and `.grok-plugin/marketplace.json` lists this repository as the one plugin.

### Acceptance

- **PG0.1** `plugin.json` `name` stays `pachakutech-presence`. `version` equals `package.json` `version`.
- **PG0.2** `.grok-plugin/marketplace.json` names the marketplace and one plugin with source `.`.
- **PG0.3** `grok plugin validate` on this repository exits 0.

### Done when

PG0.1–PG0.3 pass. Commit titled `plugin: name the marketplace at the repo root`.

## PG1 — The server command is `presence mcp`

### Goal

Grok, and any loader that reads `.mcp.json`, starts the server the npm package already ships.

### Decisions

The file is `.mcp.json` at the repository root. `command` is `presence`. `args` is `["mcp"]`. The old `mcp.json` remains only as a one-line pointer at `.mcp.json` if `grok plugin validate` or `presence setup grok` still opens it. Otherwise it goes. The command does not expand `GROK_PLUGIN_ROOT` or `CLAUDE_PLUGIN_ROOT`.

### Acceptance

- **PG1.1** A local `grok plugin install` of this directory, with `--trust`, lists an MCP server whose command is `presence` and whose args are `mcp`. `grok inspect` is the reading.
- **PG1.2** With `presence` missing from `PATH`, the session records that the server did not start, and the repository is not built as a side effect.
- **PG1.3** `presence setup grok` still registers `presence mcp` and still copies the skill. It does not also write a second server named `pachakutech-presence`.

### Done when

PG1.1–PG1.3 pass. Commit titled `plugin: the server is presence mcp`.

## PG2 — The skill a fresh install reads

### Goal

The skill that ships is the contract in decisions 8, 9, 10, and 12. Speak the reply in the same words as the text. One body. Spawn once. Retire when the conversation is over. Linux x86_64, Wayland, and a render node, or stop after the doctor lines and the roadmap sentence. The reader is off unless that person turned it on. Locate stays unused while it is off. When the tools are not connected, the model repeats the install prompt and stops.

### Acceptance

- **PG2.1** `skills/presence/SKILL.md` contains no absolute path, no `WAYLAND_DISPLAY` value, and no voice filename.
- **PG2.2** The same file is what `setup grok`, `setup claude`, and `setup codex` copy.
- **PG2.3** The description tells a model to use the plugin for the avatar and the voice, and to leave locate alone while the reader is off.
- **PG2.4** The skill contains the install card: the four steps and the links under "The install card", says the model does not run npm and does not fetch a voice, and points at `docs/plugin-roadmap.md`. The Mac card omits the Piper and Rhubarb links.

### Out of scope

| Left to | What |
| --- | --- |
| The user skill already on a development machine | It keeps outranking the bare name. This ticket does not edit `~/.grok/skills`. |
| Tour procedure | [`../start_the_tour.md`](../start_the_tour.md) stays the card. The skill points at it. |

### Done when

PG2.1–PG2.4 pass. Commit titled `plugin: a portable skill for the body and the voice`. The roadmap path may land in the same commit as PG6.

## PG3 — The reader can be off

### Goal

`PRESENCE_SCREEN_TEXT=off` skips the page reader. The rest of the daemon comes up.

### Decisions

`off` is matched before the fallthrough. The thread in `screen_text::spawn` is not started. Heat, screencopy for the disc, speech, and the stage line are unchanged. `queryScreenText` returns the current columns and an empty word list, and the reply says the reader is off. Locate, highlight-and-speak, and the tour's glass read return that state before they open a window or run tesseract. Unset still means the reader on, so a daemon started from a shell keeps today's behavior.

`greet_the_jetsons.md` GJ0.1 says any other string selects Tesseract. When that ticket is written against this tree, `off` is the exception. This ticket adds one sentence there so the two plans agree.

### Acceptance

- **PG3.1** With `PRESENCE_SCREEN_TEXT=off`, a daemon start leaves no `tesseract` child, and a later `queryScreenText` is empty and names the off state.
- **PG3.2** Unset and `tesseract` still run `--psm 3` on the whole frame. `trt` and `vpi` still follow today's fallthrough.
- **PG3.3** A locate while the reader is off returns the off state and starts no browser and no `tesseract`.
- **PG3.4** Heat still publishes, and a speak still accepts.

### Done when

PG3.1–PG3.4 pass. Commit titled `screen-text: an off switch for the reader`.

## PG4 — The first spawn starts the daemon when the gate passes

### Goal

The runtime is already installed. Calling `spawnPresence` with the socket down is enough to get the body, on a machine the gate accepts, with the reader off.

### Decisions

The start happens inside the first `spawnPresence` whose socket is down and whose `presence` bin is already on `PATH`. The checks are decision 4, in the MCP process, before any exec. Failure returns those lines and the roadmap sentence, and does not exec. The arm64 and darwin wording is PG7. Success execs the bundled binary the same way `presence daemon start` does. The child environment is the MCP environment. When `PRESENCE_SCREEN_TEXT` is unset, the child gets `off`. A value already set is passed through. A socket that is already up is used as it is. Import of the server does not exec. `notify-send` is not the spawn failure path.

### Acceptance

- **PG4.1** Socket down, gate passing, variable unset: the spawn starts the daemon, the child environment has `PRESENCE_SCREEN_TEXT=off`, and the presence id comes back with `avatar: true` once the socket accepts.
- **PG4.2** Socket down, `WAYLAND_DISPLAY` empty or the arch not `x64`: no daemon process, and the tool result is the doctor lines. Linux `arm64` and `darwin` use the PG7 lines.
- **PG4.3** Socket already up: no second daemon, and the existing reader's environment is untouched.
- **PG4.4** `PRESENCE_SCREEN_TEXT=tesseract` in the MCP process: the child the server starts keeps `tesseract`.

### Out of scope

| Left to | What |
| --- | --- |
| [`speech_packaging.md`](speech_packaging.md) | A missing voice still accepts the speak and logs the missing model. The person supplies Piper and Rhubarb. The model does not fetch an `.onnx`. |
| A daemon the person stopped on purpose | The next spawn may start it again. A stop stays `presence daemon stop`. This ticket does not add a refuse-to-restart flag. |
| `presence` missing from `PATH` | Decision 12. The model prompts for the install and does not reach this exec. |

### Done when

PG4.1–PG4.4 pass. Commit titled `plugin: start the daemon when the gate passes`.

## PG5 — One MakeHuman body, named in doctor

### Goal

Doctor and the skill say which figure this plugin stands up, and a manifest that is a different skeleton fails the load that already exists.

### Decisions

Doctor prints one body line: the manifest path it resolved, the joint count, and the jaw joint name, from the manifest the daemon would load. The expected count is the count in the shipped GLB. A `local_gaussian` manifest missing `Breathe` or `Point` keeps the error `manifest clips need Breathe and Point`. The skill sentence is decision 9. No retarget, no new clip, no ACE payload on this path.

### Acceptance

- **PG5.1** `presence doctor` prints the shipped manifest path, the joint count, and the jaw joint when the binary and the assets are present.
- **PG5.2** A `local_gaussian` manifest without `Point` still fails with `manifest clips need Breathe and Point`.
- **PG5.3** The skill states that a replacement avatar is another export of this skeleton through `PRESENCE_AVATAR_MANIFEST`, and that the tool list does not take a mesh.

### Done when

PG5.1–PG5.3 pass. Commit titled `plugin: the body is the MakeHuman proxy`.

## Where it runs

The agent is not the platform. Any model at the user interface can call the runtime we already have. The platform is the machine that runtime runs on. A platform is called available only after a recorded spawn, point or breathe, speak, and retire on that machine. Recognition is progress on a planned machine. It is not availability.

| Band | What | At the announcement |
| --- | --- | --- |
| Any agent at this user interface | Grok through this plugin, Claude through the same folder, Codex through `presence setup codex`, and a frontier model in the browser through the landed extension ([`browser_plugin_bridge.md`](browser_plugin_bridge.md), [`complete/BR1_BR4_browser_bridge.md`](complete/BR1_BR4_browser_bridge.md)). One runtime: Linux x86_64, Wayland layer-shell, Vulkan, the bundled ELF. The person installs that runtime, Piper, and Rhubarb. | Available. This desktop is the recorded platform. |
| Mac, then Android, then iOS | The page is [`../plugin-roadmap.md`](../plugin-roadmap.md). Andrew tests all three and targets a Mac first. He expects the Mac port to be tractable and the phone operating systems easier than [`migration_to_mobile_and_mac.md`](migration_to_mobile_and_mac.md) reads. The first Mac body is the shared-memory upload. Android and iOS still name process-or-library before a directory. This epic does not stage those binaries. | Planned. On the roadmap in that order. A platform stays planned until the ritual is recorded. |
| Named before launch, binaries elsewhere | Linux `arm64`: doctor names `linux` `arm64`, the `linux-x64` ELF is not started, and the binary stays [`greet_the_jetsons.md`](greet_the_jetsons.md) with the board table empty. `darwin` `arm64` and `darwin` `x64`: doctor names them and does not start a Linux ELF. | These two recognition rows are the progress this epic lands before the announcement. |
| Planned, named only | A Linux phone image, the neighbor of the Jetson compositor probe. A compositor that does not advertise `zwlr_layer_shell_v1`. | On the roadmap. No ticket in this epic. |
| A second room | ACE on the stage line. AO0–AO5 have landed. The Kit table stays empty. AO6 has not started. The desktop body stays the Gaussian on the layer shell. | Named as a room on this runtime. Not a plugin operating system. [`../ace-avatar.md`](../ace-avatar.md). |

The number of planned platforms this epic itself moves before launch is two: the Linux `arm64` recognition row and the `darwin` recognition row. The Mac, Android, and iOS ports are the next machines he will test, in that order, and they live in the migration note. The marketplace file may land in the repository before the recognition rows. The announcement quotes [`../plugin-roadmap.md`](../plugin-roadmap.md). Available and planned are the two words it uses.

## PG6 — The roadmap a launch can quote

### Goal

The map above is a page a person can read, and the README points at it.

### Decisions

The page is `docs/plugin-roadmap.md`, drafted 26 December 2026 with the platform table, the contract that already travels, and the test order Mac, then Android, then iOS. It is the text the launch note quotes. This plan stays the tickets. The README links it from `### Other platforms`. The skill's roadmap path is the same page, and that sentence lands with PG2.

### Acceptance

- **PG6.1** `docs/plugin-roadmap.md` lists the four bands, names the two platforms this epic moves, and says a platform is available only after a recorded spawn, point or breathe, speak, and retire.
- **PG6.2** The README's Other platforms section links that page.
- **PG6.3** The skill and the install prompt name that page.

### Done when

PG6.1–PG6.3 pass. Commit titled `plugin: the roadmap a launch can quote`.

## PG7 — Name arm64 and darwin before the launch

### Goal

Doctor and the spawn failure name the two planned platforms, and neither starts the bundled Linux x86_64 daemon.

### Decisions

Today every non-match shares one string: `found ${process.platform} ${process.arch}; this package's daemon is Linux x86_64 only`. Linux `arm64` gains its own line: the platform and arch that were found, that the bundled ELF was not started, and that the next step is [`greet_the_jetsons.md`](greet_the_jetsons.md). `darwin` with `arm64` or `x64` gains its own line: the platform and arch, that a Linux ELF was not started, and that the next step is [`migration_to_mobile_and_mac.md`](migration_to_mobile_and_mac.md), first body the shared-memory upload. Android, `arm`, and any other pair keep the existing sentence and gain the roadmap path. `package.json` `cpu` stays `["x64"]`. No `daemonDir` helper lands here. The Jetson board table and the Kit table stay empty.

### Acceptance

- **PG7.1** On a reported `linux` `arm64`, doctor prints the arm64 line, and a spawn with the socket down does not exec `native/linux-x64/presence-daemon`.
- **PG7.2** On a reported `darwin` `arm64` or `darwin` `x64`, doctor prints the darwin line, and a spawn with the socket down does not exec a Linux ELF.
- **PG7.3** On `linux` `x64` with the gate passing, PG4.1 still starts the daemon.
- **PG7.4** Another platform keeps the existing doctor sentence and includes the roadmap path.

### Done when

PG7.1–PG7.4 pass. Commit titled `plugin: name arm64 and darwin before a launch`.

## Order

PG0, PG1, and PG2 land without a daemon change. PG3 is the switch PG4 passes to a daemon it starts. PG5 can land with PG2's skill sentence and a separate doctor line. PG6 is the page the skill already names. PG7 is the two rows the announcement waits on. The plugin is announced when PG0–PG7 have landed. None of these tickets flip `cpu`, vendor a voice, stage an arm64 or darwin binary, or open AO6.

## Out of scope

| Left out | Where it stays |
| --- | --- |
| Piper, the voice file, Rhubarb, and a model fetching them | [`speech_packaging.md`](speech_packaging.md). The person supplies them. |
| Joint names on the stage line, Audio2Face, an ACE graph | [`stage_for_ace.md`](stage_for_ace.md), [`../ace-avatar.md`](../ace-avatar.md) |
| An arm64 binary, a Mac binary, Android, a phone | [`migration_to_mobile_and_mac.md`](migration_to_mobile_and_mac.md), [`greet_the_jetsons.md`](greet_the_jetsons.md). This epic only names the first two. |
| The GPU reader, TensorRT, a perception peer | [`perception_peer.md`](perception_peer.md), [`greet_the_jetsons.md`](greet_the_jetsons.md) |
| A catalog of further MakeHuman files | A later asset ticket, after PG5 |
| New MCP tools, a mesh argument, an official xAI marketplace listing | Not this epic |
