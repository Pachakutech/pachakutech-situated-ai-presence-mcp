# Session summary, 9 December 2026

*What we covered tonight, what exists as a result, what has and has not been tested, and my closing view on latent-state tracking in the presence layer. Nothing was changed in the repo and no probe or experiment was run. Every item below is a document or a plan.*

## 1. How the evening went

You started from two papers (LatentTrack and Recursive State-Augmented Language Models) and a question about how a hypernetwork and a filtered latent fit together. We then asked whether that idea could become shared, queryable perceptual memory for the presence layer, read the daemon, and ended with plans that **test for value before building anything**. That ordering (baseline first, kill criteria stated up front) is also now in your preferences.

## 2. Tickets from tonight

| # | Ticket | Artifact | Status | First action | Stop condition |
|---|---|---|---|---|---|
| A | How the papers work (latent filter, hypernetwork, predictor, training versus deployment) | chat | Settled | none | n/a |
| B | Shared latent state across several frozen models: components, client-model conditions, training, mobile, sidecar, perceptual memory, daemon review | `shared-latent-state-interface.md` (sections 1 to 15) | Draft v5 | read it; decide which experiments, if any, to run | see section 3 of this summary |
| C | Heat grid as a shared dependency: raw per-cell signals, stamped field, regional OCR behind a backend trait, picture-region proposer | `heat_as_shared_dependency.md` | Plan, not started | P0: measure dirty-cell fraction and OCR cost on real sessions | regional OCR fails equivalence with full-page OCR, or the savings are small |
| D | Focus-event log and next-app baseline | `focus_log_and_next_app_baseline.md` | Plan, not started | F0: probe the real Hyprland event stream for a day | the order-1 Markov baseline already meets the need |
| E | Leases and handles on the time-rectified bus | `lease_and_handle_design_note.md` | Design note | L1: a broker over the existing webcam slots with no behavior change | frame time regresses, or no consumer outside the present loop needs the bus |

How they connect: **C** gives the screen a cheap, stamped change signal. **D** gives a free label stream and a baseline to beat. **E** is the safe way for models and later perception actors to consume what C produces. **B** is the theory that sits on top and is only justified if C and D show headroom.

## 3. What we found in the code (daemon, `master`)

- OCR does double work: a second CPU screencopy of the whole frame, a PPM written to disk, a spawned `tesseract --psm 3`, every pass, although the heat shader already knows which cells hold changing text.
- The blended heat value cannot be reused as a change signal (it mixes static and moving terms, is masked under the disc and marks, and has no frame stamp). It needs a second per-cell signals buffer.
- Regional OCR changes the `queryScreenText` wire format: words would carry their own read frame and age. The locate and tour code that reads it must be checked first.
- The compositor event watcher handles only lock and the screensaver, does not reconnect, and can be generalized into the source for focus events.
- The existing buffer plans (webcam slots, Argus kinds `1` to `5`) are already a one-consumer lease. The design note names it instead of replacing it.

## 4. What is proven and what is not

| Claim | Basis |
|---|---|
| The papers' mechanics (z, heads, hypernetwork, training versus deployment) | read from the PDFs; explained and corrected tonight |
| Latent state beat full-context in the papers | **No.** Full context was better in every test reported (about 4 points at four turns, about 22 at six to eight when the first clue mattered, and on MultiRC). The state's wins were constant memory and uncertainty |
| The state is cheap | **No for latency** (6 to 8 times slower per episode on GPT-2 small CPU); yes for persistent size (3.3 KB against a growing cache) |
| High-rate sensory streams benefit | **Untested** in the papers |
| Mobile or quantized or large-model behavior | **Untested** |
| OCR on Vulkan beats Tesseract on your screens | **Unmeasured.** Candidate runtimes are young and have only self-reported results |
| Savings from regional OCR (for example 3x less CPU) | **A target.** P0 exists to get the real numbers |
| Hyprland event names for focus | From my memory of the protocol; **to verify** in F0 |

## 5. Final thoughts on latent-space tracking in this runtime

These are my judgments, based on the papers and the code, not results.

**1. Where I'd not build it: the sidecar's memory of user decisions.** The decisions are rare, the sidecar already has a large context window, and the paper's evidence is thin there. A ledger summary in the prompt, or a small preference model passing typed fields, will almost certainly do as well. Keep recording and publishing the decisions (you rated that useful on its own), but do not put a latent on them.

**2. Where it is most plausible: high-rate sensory streams with named readouts.** Volume, luminance and screen activity are free labels with plenty of data, and a latent has real jobs a direct readout cannot do: forecasting the next seconds, a **surprise** signal (prediction against what actually arrived), fusion across camera, mic and screen, and retrieval of similar past moments. The part of the papers that carries over is the **filtering** half (a recurrent summary plus a prior and a posterior, whose gap is surprise). The hypernetwork half is not needed for this.

**3. The cheapest honest version may not need a neural latent at all.** The first rung is the heat field's own per-cell signals with a moving-average or linear forecast; surprise is the residual. That already tests whether "novelty against a prediction" is useful in your system, with no training. A small recurrent filter earns its place only if it beats that on held-out sessions. I would expect the simple forecast to capture a large share of the value, but that is a guess and the plan is built to check it.

**4. Next-tool prediction: the label problem is solved, the lift is the question.** Focus changes are free labels. A Markov model over recent apps probably captures most of the app-to-app regularity. A latent can only add something if it sees what the baseline cannot: **what is on the screen** (text, pictures, activity). That is exactly where data is thinnest and where the proposed margin (at least 5 top-3 points on held-out days) has to be earned.

**5. Steering other models with a shared latent: last, not first.** It needs weight or activation access (not available on OS-owned mobile models), the papers tested only GPT-2 small on synthetic tasks, and typed channels plus a queryable store give most clients what they need without touching a model. If it ever comes, the lease and handle layer and the named-readout contract are the parts that make it possible.

**6. The idiom already fits.** Your runtime's habits (typed channels with `sampledNs` and `ttlMs`, untrusted-tier perception, state that cannot approve actions, clear-on-hide, newest-wins mailboxes) are what a latent readout needs. If a latent proves useful, it enters as one more expiring channel and one more set of handles, not as a new kind of thing. If it does not, none of the groundwork is wasted: the heat field, the focus log and the broker each stand on their own.

**Order of work I would follow:** heat P0 and focus F0 (both produce data with no risk), then the heat signals and regional OCR (a saving you can measure), then the broker L1, and only then a forecaster with a surprise readout. Stop at the first rung where the simple version is good enough.

## 6. Open items that need you
- Whether the `queryScreenText` change (per-word read frame and age) is acceptable, or the book must publish the old whole-frame shape only.
- The capture clock (10 Hz) as the cadence for all derived products: acceptable, or does anything need faster?
- The focus log's denylist of applications and retention period.
- Whether the Vulkan inference spike should target Intel first (your reference machine) or the Jetson.

## 7. Files from tonight
- `shared-latent-state-interface.md`: theory, interface design, sidecar, perceptual memory, daemon review (draft v5)
- `heat_as_shared_dependency.md`: plan P0 to P5
- `focus_log_and_next_app_baseline.md`: plan F0 to F4
- `lease_and_handle_design_note.md`: design note L0 to L5
- `session_summary_9_dec_2026.md`: this file
