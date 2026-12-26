# NOCA, Skydive-style agents, and the Presence MCP: overlap, seams, and a joint path

*Review, December 25, 2026. Written against `master` of [pachakutech-situated-ai-presence-mcp](https://github.com/Pachakutech/pachakutech-situated-ai-presence-mcp) (commit `8fb8303`), the [NVIDIA/NOCA](https://github.com/NVIDIA/NOCA) repo and [docs](https://docs.nvidia.com/noca/latest/llms.txt), NVIDIA's [Five Controls](https://research.nvidia.com/ai-security/five-controls-help-keep-computer-use-agents-within-scope) post, and OpenAI's [Meet Skydive](https://openai.com/index/meet-skydive/). Tags: **[NOCA]** NOCA docs state it, **[code]** your repo does it, **[vendor]** a vendor page or press report, **[inference]** my reasoning, **[verify]** check before building on it.*

---

## 1. Bottom line

1. **They point in opposite directions.** NOCA is a channel from an agent *to a machine*: it observes an isolated target and drives its mouse, keyboard, accessibility actions, browser and shell. Presence is a channel from an agent *to a person*: it perceives the person's own glass continuously and answers with highlights, speech, a body and tours, and every decision goes back through the person's hand (T0). The functional overlap is thin; both look at a screen and both keep authority outside the model.
2. **They share a philosophy, in compatible shapes.** NOCA binds each action to a versioned observation, binds approvals to the exact call, and gates completion on evidence **[NOCA]**. Presence stamps messages with time and TTL, keeps the person's click as the only decision writer, and lets learned parts only tighten **[code]**. Each can trust the other's outputs without loosening its own rules.
3. **Cleanest split: NOCA does, Presence shows and asks.** NOCA's locks "do not exclude a human" and approvals happen in a CLI/TUI **[NOCA]**. Presence is a ready surface on the person's glass for visibility, consent and human-activity sensing. NOCA is a set of hands with stronger action controls than Presence should ever grow (your `ViewerMove`-only test G11).
4. **One hard wall: X11 vs Wayland.** NOCA's Linux computer controller needs X11; "a Wayland-only session does not provide that path" **[NOCA]**. Presence is Wayland-only (Hyprland, `zwlr_screencopy`) **[code]**. They can't act on the same Linux desktop today. You can meet without fixing that (§5); fixing it is the largest joint piece of work (§6.5).
5. **Versus Skydive-style apps, the overlap is Presence's *output* side** (overlays, annotation, voice). Skydive, Claude computer use, Gemini (Mac) and Copilot Actions are closed, target macOS/Windows, and stream to their own model **[vendor]**. Presence's distinct offer is a model-agnostic, local-first, typed, auditable presence on a Linux GPU desktop that any agent can borrow.

---

## 2. What each system is

| | **Presence MCP + daemon** | **NOCA** | **Skydive (OpenAI)** | **Others** |
|---|---|---|---|---|
| Purpose | Agents manifest on the person's screen: mark, speak, guide, tour; observe the response | Research toolkit for secure computer use on isolated targets, with approvals, actions and outcomes inspectable | Consumer agent that operates your Mac/PC by voice or text, in real time, on your own screen | Claude: same machine, connectors first. Gemini (Mac): background window. Copilot Actions: separate agent account **[vendor]** |
| Whose screen | The person's live Wayland session **[code]** | A target (Multipass VM, SSH machine, local desktop); agent runs in an OpenShell sandbox **[NOCA]** | The person's screen **[vendor]** | Same (Claude) or separate (Gemini, Copilot) |
| Perception | Continuous multi-rate GPU blackboard: ~10 Hz capture (dma-buf stays on GPU), heat grid, OCR columns (~2.5 s, ~8 s TTL), webcam. Dense data never crosses a socket **[code]** | On demand: screenshots and accessibility trees, retained with `state_id` and a 30 s TTL; browser; terminal **[NOCA]** | Live video of the desktop plus audio tokens, streamed to the model **[vendor]** | Mostly screenshot loops |
| Acting | Highlight, speak, avatar, tours. Scroll only in its own viewer windows after a T0 start. No click/key path, by type **[code]** | Full input, semantic actions, browser, shell, file transfer **[NOCA]** | Click, type, scroll, drawn overlays **[vendor]** | Click and type |
| Authority | Tiers T0–T3; only T0 (physical input) writes decisions; MCP policy gate; learned parts only tighten **[code]** | Observation-bound actions, exact-call approvals, evidence-gated completion, credentials kept on host, scoped egress **[NOCA]** | User input overrides the agent; pauses before consequential actions; real-time safety monitors **[vendor]** | Varies; Anthropic says no sandbox between Claude and your apps |
| Models | Any MCP client plus LFM3 sidecar at T3 **[code]** | Any OpenAI-compatible endpoint, per role **[NOCA]** | GPT-6.1 Terra **[vendor]** | Vendor only |
| Extensibility | *Is* an MCP server | *Is* an MCP client (stdio, Streamable HTTP, SSE; host or sandbox placement) **[NOCA]** | No published API/MCP route **[vendor]** | Closed |
| Platform | Linux x86_64, Wayland/Hyprland, Vulkan; Jetson planned | Operator: macOS, Linux, WSL2. Targets: Linux (X11), Windows, macOS **[NOCA]** | macOS, Windows **[vendor]** | Mac and/or Windows |
| License | Yours | Apache-2.0 | Proprietary | Proprietary |

---

## 3. Where they overlap (thin, mostly philosophy)

| Area | Presence | NOCA | Conflict? |
|---|---|---|---|
| Screen observation | Continuous, GPU-resident, for placement/locate/tours | Discrete, retained, to authorize actions | **No.** Presence readouts can't authorize a NOCA action; NOCA snapshots are too heavy for 10–30 Hz loops. |
| Stale-state protection | `sampledNs`, TTL, generation-checked leases (planned) | `state_id`, `root_generation`, `resource_epoch`, 30 s TTL, live preflight (focus, geometry, occlusion) | **No.** Same idea reached independently. |
| Human in the loop | T0 click, start-press for T2 tours, tours pause on the person's scroll/pointer/key (G6–G8) | `task respond --decision approve\|deny`, input requests, `task inject`, via CLI/TUI | **Complementary.** NOCA has the binding, Presence has the surface. |
| Audit | Ledger with `decidedBy: T0`, phrase flags | SQLite store, events, MCP audit, evidence citations | **Complementary** (§6.4). |
| Overlays | Core product | None | Skydive overlaps here, NOCA doesn't. |

---

## 4. Unique value propositions

**Presence**
- **Agent-to-person channel as a contract.** Typed marks, speech bound to sentences, tours, a body that yields and seats by heat. Skydive draws annotations only for its own model **[vendor]**; Presence gives that to any MCP client.
- **Local, continuous, high-rate perception that stays local.** Frames stay on the GPU; only thin messages move. Skydive streams the whole desktop to the cloud **[vendor]**.
- **Decisions with provenance.** A T0 click is a recorded fact with an owner, not "the model thinks the user agreed."
- **Linux GPU desktop.** None of the commercial agents compared [here](https://innvesti.com/reports/chatgpt-skydive-windows-vs-desktop-computer-use-agents-2026/) targets Linux; NOCA can't drive Wayland.
- **NVIDIA perception path.** Argus/TensorRT peers and the Omniverse/ACE stage are planned blackboard writers **[code]**.

**NOCA**
- **Hands with strong guarantees:** observation-bound transactions, preflight, idempotency, explicit outcome facts.
- **Containment:** sandbox, host-held credentials, argument-bound tool calls, egress allowlists.
- **Evidence-gated completion:** the model can't declare done.
- **Breadth and model freedom:** desktop, browser, terminal on three OSes; model-free Lite mode.

**Skydive-style agents:** speed (OpenAI reports ~2 min vs ~11 at similar accuracy), live-video perception, polish. They are products, not platforms you can compose with.

---

## 5. Where they meet today with little or no new code

### 5.1 Presence annotates the NOCA target's viewer window
NOCA's quickstart opens a "View desktop" page in a browser on the operator machine **[NOCA]**. If that is your Hyprland seat, the VM desktop is a window on your glass, and Presence can already highlight and speak over it **[inference]**.
- **Gain:** a person watching a NOCA run sees *where* the agent will act, narrated, with no NOCA changes.
- **Mapping:** NOCA's `capture_to_desktop_transform` gives target pixels; a second transform takes them to the viewer canvas, whose rectangle comes from Hyprland window geometry plus letterboxing **[verify]**. Presence UV is a fraction of the composited output.
- **Limit:** read-only; approvals still use the CLI until §6.1.

### 5.2 A NOCA agent calls Presence as an MCP server
`noca mcp add presence --command <presence-mcp> --execution-host host` **[NOCA]**. Notes:
- **Environment:** NOCA's Linux host relay is a systemd user service; your README warns such a unit lacks the desktop session unless given it. Bind at least `XDG_RUNTIME_DIR` and `WAYLAND_DISPLAY` via `--env-var` **[verify]**. The daemon must already be running.
- **Operator on a Mac:** host MCP runs on the operator machine, so stdio won't reach a Linux Presence. Run the NOCA CLI on the Linux box, or add a Streamable HTTP transport to the binding (small work).
- **Approval friction:** NOCA requires approval for every MCP tool call unless the task is pre-approved **[NOCA]**. See §6.6.

The NOCA agent is **T2** to Presence; existing limits hold (tours wait for a T0 start press, no decision writes) **[code]**.

### 5.3 NOCA as source gatherer for research tours
A NOCA run browses on the isolated target, then calls `showCitations` or `createProject` with public URLs. The person tours them on their own glass and keeps or denies with T0 clicks. Risky browsing stays in the sandbox; only URLs cross, and `openSource` opens only listed sources **[code]**.

---

## 6. Where a little work makes them meet properly

Ordered by value per unit of work. Each has a kill test, per your rule to prove value before instrumenting.

### 6.1 On-glass approvals for NOCA (small; highest value)
A host-side **bridge** process:
1. Polls `noca task status` for pending tool approvals **[NOCA]**, reading the call's arguments, target and `state_id` **[verify what `status` exposes]**.
2. Maps the target to UV (§5.1 or §6.5) and opens a Presence approve task: highlight the target and say the action ("click Send in Thunderbird").
3. Reads the ledger filtered to `decidedBy: T0` **[code]** and calls `noca task respond --decision approve|deny` **[NOCA]**.

Why it is sound: NOCA wants approval tied to the exact call and observation; Presence already ties a decision to an active item within TTL. The path is **T0 → bridge → NOCA host CLI**, never MCP, so the agent being approved can't reach it. If the person is slower than the observation TTL, NOCA's preflight rejects the stale action and the agent re-observes, which is the right failure.

**Kill test:** time-to-approve and wrong-approval rate vs the TUI on a scripted run. Stop if not faster or not more accurate.

### 6.2 "Human touched it": Skydive's input priority for NOCA (small, same desktop only)
NOCA's resource epoch need not advance on human activity **[NOCA]**. Presence sees T0 input and per-cell heat changes. When the person's input or a heat spike lands inside the region of an active NOCA action, the bridge calls `noca task pause` (or `task inject` with a note). This is Skydive's "your input takes priority" **[vendor]**, enforced outside both models, reusing your G6–G8 tour-pause logic.
**Kill test:** count person/agent collisions (same window within ~1 s) on recorded runs, with and without the bridge.

### 6.3 Presence readouts as cheap hints for NOCA executors (small)
Screen-text columns, `locate` boxes and heat cost far less than a vision-model screenshot (your `frontier_token_savings.md`). Offer them as **hints only**; NOCA already says parser labels "cannot be substituted for semantic references." The executor uses the hint to decide where to look, then takes a NOCA observation to act.
**Kill test:** model requests and tokens per completed step, with and without hints, on a fixed task set.

### 6.4 Cross-citing audit (small)
- **NOCA → Presence:** a requirement like "the user approved items 3 and 5" cites a Presence ledger entry as evidence; needs an export NOCA accepts as an eligible observation **[verify NOCA's evidence types]**.
- **Presence → NOCA:** a highlight or tour step caused by NOCA carries its `task_id` and `request_id`, so "why is this here?" has a traceable answer.

### 6.5 A Wayland/wlroots provider for NOCA's computer controller (medium to large; the big unlock)
Lets NOCA act on the person's own Hyprland seat while Presence shows and asks on the same glass. NOCA is Apache-2.0 with a provider boundary per platform **[NOCA]**.
- **Capture:** `zwlr_screencopy`, already in your daemon; a NOCA observation could be served from the daemon's latest frame stamped with `sampledNs`, avoiding a second capture pipeline.
- **Input:** wlroots virtual-pointer/keyboard protocols **[verify Hyprland support and permissions]**.
- **Preflight (focus, geometry, occlusion):** Hyprland IPC **[verify coverage]**.
- **Semantic lane:** AT-SPI runs over D-Bus, not X11 **[inference; verify toolkit coverage]**.
- **Epoch:** feed Presence's human-activity stamps into `resource_epoch`, so human activity invalidates observations at the source for every NOCA caller.

**Kill test:** only start after §6.1 and §6.2 pay off against a VM target.

### 6.6 Upstream asks to NOCA (small to propose)
- Honor MCP read-only tool annotations for approvals so `locateScreenRegion` and `queryProject` don't each need a click (mark your read tools accordingly).
- An approval-presenter hook, so on-glass consent is supported rather than polled.
- An external activity input to `resource_epoch`.

### 6.7 Tie-in to the latent hub (background)
NOCA accessibility snapshots pair a node's name and role with its exact pixel rectangle: independent, simultaneous views of one UI element, i.e. the "good view" pairs the hub scoping doc needs for rotation cards and anchor probes (`platonic_hub_tracker_scoping.md`, Phases 0–1). In return, hub surprise could flag a probably-stale NOCA observation before the 30 s TTL **[inference]**.

---

## 7. Rules for the joint
1. **Two lanes, never merged.** Presence readouts are hints; NOCA observations are authority. No Presence message carries a NOCA `state_id`; no NOCA observation writes a Presence decision.
2. **Every NOCA approval through Presence is a T0 act.** The bridge forwards only `decidedBy: T0` decisions, for the exact request ID shown.
3. **A NOCA agent is T2 to Presence**, with T2's limits and rate gate.
4. **Keep pre-approval narrow.** Don't use `--approve-tools` to skip on-glass clicks; it covers the whole task.
5. **Presence never grows hands.** Actions belong to NOCA (or another controller) with its preflight; G11 stays a type-level guarantee.
6. **Taint flows across.** Content NOCA read on a target is perception-tier when shown, and untrusted for T3 sidecar proposals.

---

## 8. The wider Skydive landscape: where Presence sits
The market is splitting **[vendor]**:
- **Same glass, closed:** Skydive and Claude act on your screen with your cursor; Skydive adds overlays and input priority.
- **Separate workspace:** Gemini (Mac) uses a background window, Copilot Actions a separate account, NOCA an isolated target.

Separate-workspace agents are safer but invisible; same-glass agents are visible but closed and cloud-streamed. **Presence is an open, local layer that gives a separate-workspace agent a same-glass presence with typed consent**: Skydive-style overlays and input priority for agents from any vendor, on a platform those products don't serve.

Lessons to take: make input priority general (§6.2); treat Skydive's "pause before sending a message or permanently deleting files" as the list of NOCA calls the bridge always surfaces; keep readouts, never frames, leaving the device.

---

## 9. Open items to verify
1. What `noca task status` exposes for a pending approval (arguments, target point, `state_id`).
2. Which environment variables the Presence binding needs when NOCA's relay spawns it.
3. Viewer canvas geometry of NOCA's "View desktop" page (letterboxing, scale).
4. Hyprland support for virtual-pointer/keyboard and its permission prompts.
5. Whether NOCA evidence rules accept an external record (a ledger export).

---

## Sources
- NVIDIA/NOCA: [repo](https://github.com/NVIDIA/NOCA); docs: [llms.txt index](https://docs.nvidia.com/noca/latest/llms.txt), [requirements](https://docs.nvidia.com/noca/latest/docs/quickstart/requirements.md), [agent](https://docs.nvidia.com/noca/latest/docs/how-it-works/agent.md), [controllers](https://docs.nvidia.com/noca/latest/docs/how-it-works/controllers.md), [MCP](https://docs.nvidia.com/noca/latest/docs/docs/mcp.md), [Lite mode](https://docs.nvidia.com/noca/latest/docs/how-it-works/agent/lite-mode.md), [CLI reference](https://docs.nvidia.com/noca/latest/docs/docs/cli-reference.md).
- NVIDIA Research, [Five Controls That Help Keep Computer-Use Agents Within Scope](https://research.nvidia.com/ai-security/five-controls-help-keep-computer-use-agents-within-scope).
- OpenAI, [Meet Skydive](https://openai.com/index/meet-skydive/); [Innvesti comparison](https://innvesti.com/reports/chatgpt-skydive-windows-vs-desktop-computer-use-agents-2026/), Dec 19, 2026; [The Verge](https://www.theverge.com/ai-artificial-intelligence/1055846/openai-skydive-chatgpt-computer-use).
- Repository: `README.md`, `docs/plans/presence_command_layer.md`, `docs/plans/command_layer_protocol.md` (tests G1–G14), `docs/frontier_token_savings.md`.
