# Focus log and next-app baseline

*Draft plan, written against `daemon/` on `master`. Facts read from the code are marked **[code]**. Hyprland event names are from my knowledge of its socket2 protocol and are marked **[verify]**: run the probe in step F0 before relying on them.*

## 1. Goal

Answer one question cheaply and honestly: **can the daemon predict the next application or window the person will move to, better than a trivial history model?** The log feeds that question. It also becomes the labeled "next tool" stream for the contextual layer, which the OCR keywords, picture embeddings and latent filter must later beat.

Out of scope here: the heat-grid work (own plan), the image encoder, and the latent filter. This plan produces the data and the baseline they are measured against.

## 2. What exists

- **[code]** `spawn_hypr_lock_watch` in `overlay.rs` opens `$XDG_RUNTIME_DIR/hypr/$HYPRLAND_INSTANCE_SIGNATURE/.socket2.sock`, reads lines, and reacts only to `lock`, `unlock`, and `openwindow`/`closewindow` for the `org.omarchy.screensaver` class. It returns silently if the env var or connect is missing, and it does not reconnect after a Hyprland restart.
- **[code]** Persistence conventions: files `0600`, directories `0700`, append-only JSONL (`ledger.rs` watch file), data root from `XDG_DATA_HOME` else `~/.local/share/pachakutech/` (`project.rs`). The phrase ledger is in memory only and capped.
- **[code]** The daemon has a session-hidden state (lock, screensaver, sleep, 120 s idle) that already pauses capture. The focus log should pause with it.
- **[code]** `docs/plans/migration_to_mobile_and_mac.md` exists, so the source must not be Hyprland-only by construction.

## 3. Design

### 3.1 One shared compositor-event subscriber
Replace the single-purpose watcher with a small subscriber thread that parses every socket2 line into a typed `CompositorEvent` and fans out to listeners (the existing lock and screensaver logic becomes the first listener; the focus recorder is the second). Benefits: one connection, one parser, reconnect with backoff, one place to add the Mac or Android equivalents later. Behavior of the lock and screensaver paths must not change, and their current tests (or a new test over recorded lines) must pass.

```
trait FocusSource { fn events(&mut self) -> Receiver<CompositorEvent>; }   // Hyprland first
enum CompositorEvent {
  Focus   { class, title_hash, address },   // activewindow / activewindowv2   [verify]
  Workspace { name },                        // workspace / workspacev2         [verify]
  Open    { class, address },                // openwindow
  Close   { address },                       // closewindow
  Fullscreen(bool), Lock, Unlock, ...
}
```

### 3.2 What is recorded
One JSONL record per focus change, plus session boundary markers:

```json
{"t_wall":"2026-12-09T22:51:03.412-08:00","t_mono_ns":123456789,"kind":"focus",
 "class":"firefox","title_hash":"a1b2c3d4","workspace":"3","prev_class":"kitty","dwell_prev_ms":18400}
{"t_wall":"...","kind":"session","state":"hidden","reason":"lock"}
```

- `class` is the application class. `title_hash` is a salted hash (salt stored beside the log, never in it) so repeated windows can be recognized without storing titles. Raw titles are **not** stored by default.
- Session markers (`hidden` with reason lock, screensaver, sleep or idle; `visible`) so the analysis never predicts across a gap.
- Written by one recorder thread from the listener channel. The overlay thread never blocks on it, and a full channel drops the oldest record and counts the loss.

### 3.3 Storage and privacy
- Path: `$XDG_DATA_HOME/pachakutech/focus/YYYY-MM-DD.jsonl`, modes as in `ledger.rs`. Local only: nothing in this log goes through the socket, the MCP binding or the publish API unless a later, explicit plan adds it behind the policy gate.
- **Off by default**, enabled by `PRESENCE_FOCUS_LOG=1` for the first run. Startup prints one line saying where it logs.
- Denylist (config, exact class match) of applications never recorded, e.g. password managers; a denied window is recorded as `class:"(excluded)"`, so the sequence keeps its shape without the name.
- Retention: delete files older than N days (start with 90); a `presence focus clear` CLI or socket command deletes everything and reports a count.
- No frames, text or URLs are in this log. Raw titles would be the largest leak, which is why they are hashed.

### 3.4 Sessionizing and labels (analysis side)
Done offline in a script, not in the daemon, so the rules can change without a daemon release.
- **Flicker filter:** a focus that lasts under 1 s is merged away (alt-tab passing through windows). Start with 1 s, and report results at 0.5 s and 2 s.
- **Sessions:** split on hidden/visible markers and on gaps over 10 minutes.
- **Example:** at each retained focus change `i`, context = the last `k` classes, hour-of-day bucket, day-of-week, workspace, current dwell; label = the class at change `i+1`. Self-transitions (same class, new window) are kept as their own label and also reported separately, because predicting "stay in the same app" is easy and inflates scores.

## 4. Baselines and evaluation

Models, all trivial on purpose:

| # | Model | Purpose |
|---|---|---|
| B0 | Most frequent class overall | floor |
| B1 | Most frequent class given hour-of-day bucket | time effect |
| B2 | Order-1 Markov: next given current | the usual strong baseline |
| B3 | Order-2 and order-3 Markov with back-off to the lower order | history depth |
| B4 | B3 plus hour-of-day and workspace as features (small logistic regression or count-based mixture) | context lift |

Metrics: top-1 and top-3 accuracy on **non-self transitions**, plus mean reciprocal rank and log-loss (calibration matters if the output will be used as a prior later).

Protocol: chronological split by whole days (train on the earlier days, test on later days), never a random split. Report per-day numbers and a bootstrap interval over days. Fix the metrics and the split rule **before** looking at results.

## 5. Decision rules
- **Not enough data:** under about 2,000 retained focus changes after filtering, report numbers but make no claim. (About two weeks of normal use is a guess; the log will say.)
- **The log is boring:** if B2 already reaches a top-3 accuracy that satisfies the intended use (for example pre-warming a tool or choosing what to surface), stop; the contextual layer is not needed for it.
- **A richer layer must earn its place:** a later model using OCR keywords, picture embeddings or the latent filter is kept only if it beats the best of B0 to B4 on held-out days by a margin fixed in advance (I suggest at least 5 points of top-3 accuracy and a log-loss improvement whose bootstrap interval excludes zero). Otherwise it is dropped.

## 6. How later work plugs in
- **Features from the heat field** (`CellField`): fraction of screen in motion, text-change rate, number of picture regions at the time of the focus change. Added as columns in the same records with no change to the format version.
- **OCR keywords:** hashed top-n terms of the new window's text a moment after the focus, behind the same privacy rules (hashed, no raw text), added only if B4 leaves headroom.
- **Output:** if the baseline is worth serving, expose `nextApp` as a typed channel `{top3, probs, sampledNs, ttlMs}`, untrusted tier. It may inform the sidecar's proposals and the UI; it never feeds the approval gate.

## 7. Steps

| Step | Deliverable | Done when |
|---|---|---|
| F0 | Probe script: connect to socket2 for a day of normal use and print raw lines to a file. Confirms which of `activewindow`, `activewindowv2`, `workspace`, `fullscreen`, `windowtitle` actually arrive and what they carry | The event list in section 3.1 is confirmed or corrected with real lines |
| F1 | `CompositorEvent` parser with reconnect, as a library module, tested on the F0 lines; lock and screensaver logic moved onto it with **no behavior change** | Existing watcher behavior reproduced from recorded lines; reconnect tested by killing the socket |
| F2 | Recorder thread and JSONL writer with section 3.3 rules, env-gated, `focus clear` command | Files created with right modes; hide and idle markers appear; a flood test drops records without blocking |
| F3 | Offline script: sessionize, build examples, run B0 to B4, report with the protocol above | Runs on the real log; numbers and day-level intervals printed |
| F4 | Review with the data: apply the decision rules in section 5 | Written decision: stop, serve the baseline, or proceed to richer features |

F0 can start today with nothing but the existing socket (a few lines of shell or Python), and it produces the data for F3 while F1 and F2 are being written.

## 8. Risks and open questions
- **Hyprland-specific:** the event names and the class concept differ on Mac and Android. The trait keeps the log schema neutral (`class` becomes bundle id or package), but the event source is rebuilt per platform.
- **Class is coarse:** a browser is one class for everything. The title hash separates repeat windows but cannot say what is in them. That is exactly where OCR or picture features might add lift, and where the baseline will look weakest.
- **Multi-monitor and special workspaces** may emit focus events that are not real attention changes; the flicker filter helps but check against F0 lines.
- **One user:** results describe your habits, not users in general; the plan makes no generalization claim.
- **Reconnect gap:** events during a Hyprland restart are lost. The recorder writes a marker on reconnect so the analysis can cut there.
