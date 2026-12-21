# One hub, many views: scoping a Platonic latent tracker for the presence daemon

*Design scoping, December 20, 2026. Nothing here is implemented or run. It is written against `master` of [pachakutech-situated-ai-presence-mcp](https://github.com/Pachakutech/pachakutech-situated-ai-presence-mcp) (`docs/vision.md`, `docs/architecture.md`, `docs/control-surface.md`, `daemon/src/`), our Dec 9 notes (`docs/plans/shared-latent-state-interface.md`, `lease_and_handle_design_note.md`, `heat_as_shared_dependency.md`), [Plato's Key](https://hazyresearch.stanford.edu/blog/2026-11-25-platos-key) (Hazy Research), and the five uploaded papers. Tags: **[paper]** a source states it, **[code]** the repo does it, **[inference]** my design reasoning, **[untested]** nobody has measured it.*

---

## 1. The short version

1. **The two new results change the shape of the Dec 9 design.** In December we framed the shared state as *one state core plus one hypernetwork writer per model* (SALM-style gated LoRA). Plato's Key and the Platonic-JEPA paper say that much of the cross-model problem is a **change of coordinates**: a rotation and one scale, fit in closed form, that maps one model's representation into another's **[paper]**. A hypernetwork is still useful, but for less of the problem than we assumed.
2. **The ideal form is a hub of rotated views.** Fix one low-dimensional, whitened hub frame H (k ≈ 256). Every encoder or model m that touches the blackboard gets one small card: mean μ_m, rotation R_m, scale s_m, layer ℓ_m. A tracker runs *in H*, over time, and its prior/posterior gap is a surprise signal. Consumers reach H through typed readouts, retrieval, GPU leases at a bandwidth they choose, or (for open-weights models only) a rotated write into their activations. This is N maps instead of N² adapters, because rotations chain (§3.1).
3. **Your hypernetwork-plus-mask idea is directionally right if it is split in three.** The tracker is a filter, not a hypernetwork. The map into a pretrained model is a rotation first; flexible maps rarely beat it **[paper]**. The mask is the one place a learned component may *act* on outputs, and it is safe exactly when it is **monotone**: it can only remove options the deterministic policy already allowed, which the daemon can check in constant time (§5.3).
4. **Yes, it can be audited by a quasi-deterministic layer that feeds the policy layer**, with one rule carried over from the command-layer work: audit outputs may only *tighten* (downgrade, revoke a lease, require a T0 click, freeze an update). Everything downstream of the encoders (rotations, tracker, probes, auditor) can be made replayable from a low-rate hub log. The encoders themselves are the non-deterministic boundary, and the audit treats them as untrusted sensors (§6).
5. **The new risk is prompt injection in latent space.** A vector derived from on-screen text, rotated into another model's residual stream, bypasses every text-level filter. Taint has to travel with hub vectors (§6.4).
6. **Per your standing rule, value first.** Phases 0 and 1 (§7) are cheap and each has a kill test. No write path into any model is built until the read-only hub has beaten direct features on a task you care about.

---

## 2. What the sources actually establish (and what they don't)

| Source | What it shows | Limits that matter here |
|---|---|---|
| **Plato's Key** (Hazy, Nov 2026) | Across 12 base LLMs (1.5B–27B, 8 families), a closed-form Procrustes rotation plus one global scale, fit on fewer than 5,000 shared facts, transfers a factual "key" hidden state: median **40.3%** transfer vs **56.5%** self-swap, i.e. **72.5%** of self-swap. Ridge, whitened rotation and a trained MLP beat it in only **2.8%** of comparisons. Chains A→B→C keep a median **97.9%** of direct A→C. **256** principal components keep **88.6%** of full accuracy; **16** keep **4.8%**. Pair-free Wasserstein Procrustes reaches **89.2%** of the paired rotation. Rotated donor keys recover **24.5%** of the recipient's "dark memories." Layer choice by mKNN similarity gives about two thirds of the transfer of layer choice by function. **[paper]** | Text only, base models, one task family (factual recall at the subject token), one swap position. Transfer is partial. "Similar" is not "usable": selection must be by function. |
| **Platonic-JEPA** (Balestriero & LeCun) | Theorem: encoders of different modalities trained with the *same positive-pair distribution over world states* and an objective unique up to rotation learn the same embedding up to one rotation each. Whitening plus a spectral gap gives that uniqueness. Kernel mismatch bounds misalignment (Thm 2). Nuisance dimensions set a floor no rotation removes (Thm 3). k spanning pairs identify the rotation; first and second moments of unpaired data cannot. **Good views** (independent observations of one scene) beat **bad views** (corruptions of one observation) and next-token: same alignment with **42× fewer samples**. **[paper]** | Finite world, injective renderings, population optima. Learned or action-conditioned predictors are outside the theorem. SIGReg uniqueness is assumed, not proved. Pair-free fitting is fragile (bad initial cluster matches, tiny pools near chance). No audio, time series, timestamp skew, or online drift. |
| **LeWorldModel** | A 15M-parameter JEPA (5M ViT-Tiny encoder, 10M predictor, 192-d latent) trained end-to-end from pixels with two loss terms: next-embedding prediction plus SIGReg (1024 random projections, Epps–Pulley test, λ≈0.1). Actions enter through AdaLN at every predictor layer. Planning 0.98 s vs 47 s for DINO-WM. Prediction error spikes on teleports (p < 0.01 in three environments) but not reliably on color changes. **[paper]** | Short horizons, offline data coverage, visual only, no exact GPU/time spec beyond "a few hours." Surprise is uncalibrated. |
| **LLM-JEPA** | Adding a JEPA term between paired views (text ↔ code) to an LLM's next-token loss improves fine-tuning across four model families and makes the views near-linearly mappable. About 2× training compute; no inference change. Dropping the generative term produced empty outputs. **[paper]** | Text-only views; paired data required. |
| **360°-JEPA** | When the exact geometric correspondence between two observations is known, it gives free dense latent-prediction targets for adapting a frozen encoder, with unchanged inference cost. Predicting already-visible content across the transform delivered **+13.06 of +13.65** mIoU gain. About 1.2–1.5 GPU-hours of adaptation. **[paper]** | Fixed-center rotations; disocclusion and scene motion break exactness. |
| **COGITAO** | Models can score high in-domain and near zero on novel compositions: e.g. **81.0% ID vs 0.1% OOD** (C1) and **95.0% vs 0.2%** (G5). **[paper]** | Grid worlds, not UIs. Useful as an audit pattern, not as evidence about our probes. |

**The synthesis** **[inference]**: Platonic-JEPA tells you *when* a shared frame should exist (shared positives over the same world, whitened, nuisance-free) and *how to train toward it* (good views). Plato's Key tells you that, even for models you did not train, a closed-form rotation into a few hundred dimensions already recovers a large, functionally useful share. LeWM tells you a tracker over such a frame can be small and that its error is a cheap surprise signal. 360°-JEPA tells you the daemon's exact transforms (scroll, window moves, camera pose) are free supervision. COGITAO tells you how the auditor should test any of this before it earns influence.

---

## 3. Efficiencies of tracking the Platonic frame

### 3.1 N maps, not N² adapters
If every model has one rotation into H, any pair talks through H: R_{A→B} = R_Bᵀ·R_A (up to scales and means). Plato's Key's chaining result (97.9% median retention, none of 1,320 chains below 86%) is the evidence that this composes **[paper]**. For the daemon this means: adding the k-th consumer costs one fit, not k−1 adapters; swapping the sidecar model costs one refit, and every probe, memory and other consumer bound to H survives **[inference]**.

### 3.2 Fitting is a thin SVD, so refits are cheap and versionable
R = UVᵀ from the SVD of the centered cross-covariance; s matches Frobenius spread. On a few thousand paired vectors of a few thousand dimensions this is a sub-second operation on any GPU **[inference; Plato's Key gives no timing]**. Consequences:
- A **rotation card** is a small, hashable artifact: (μ_m, R_m, s_m, ℓ_m, k, fit-set hash, held-out transfer score). It goes in the project store beside the encoder version.
- Model drift (new weights, a quantized build, a new Jetson image) becomes "refit and compare cards," not "retrain the writer."
- Proposition 2 sets the data floor: at least k pairs in general position for a k-dimensional rotation, more in practice **[paper]**. With k = 256, a few thousand pairs is the right order.

### 3.3 Bandwidth becomes a dial, which suits your blackboard
Fit H by PCA order (largest variance first). Then a **prefix** of the hub vector is a coarser view of the same state. Consumers subscribe to the prefix length they need, at the rate and region they need. This is the "vary bandwidth" property you described, applied to latent resolution as well as time and space **[inference]**.

Two cautions from the evidence: Plato's Key's curve is steep (16 components ≈ 5%, 256 ≈ 89%, 512 ≈ 97%) **[paper]**, so the useful prefix is task-dependent and must be measured per consumer. And PCA order is not semantic order; a probe that needs a low-variance direction gets nothing from a short prefix.

Rough budget **[inference, illustrative screen]**: a 2560×1440 output at the daemon's 40 px heat cell is 64×36 = 2,304 cells. One 256-d fp16 vector per cell is 512 B, so 1.18 MB per full frame, 11.8 MB/s at the 10 Hz capture interval. That is trivial to hold on the GPU. The real cost is the **encoder**, not the hub, which is why §3.5 matters.

### 3.4 Good views cut training data, and the daemon is full of them
Platonic-JEPA's 42× sample efficiency comes from pairing *independent observations of the same world state* **[paper]**. The daemon has these for free, already time-rectified **[inference]**:

| World state | View A | View B | Source today |
|---|---|---|---|
| A text region on screen | pixel crop from the atlas | the OCR words of that box | `screen_patch.comp`, `screen_text.rs` **[code]** |
| A browser element | pixel crop | DOM text / tab metadata from the bridge | `src/bridge/` **[code]** |
| The focused window | pixels | compositor window class and title | Hyprland `socket2` **[code]** |
| A spoken passage on a tour | Piper audio / text | the highlighted region | speech + highlight **[code]** |
| The room (mobile, Jetson) | camera frame t | camera frame t′ under known ego pose | Argus slot, ego pose planned **[code]/[plan]** |

The "bad view" trap is real here: two crops of one capture share every nuisance of that capture (theme, scale, compression), and Theorem 3 says those dimensions cannot be rotated away **[paper]**. Pair across sensors or across time, not across augmentations.

### 3.5 Surprise as a compute governor
A tracker predicts the next hub state; the error is surprise. LeWM shows this spikes on physical discontinuities from a 15M model **[paper]**. In the daemon, surprise is most valuable as a **scheduler signal** **[inference]**: run OCR, the picture encoder, or the sidecar's VLM only on cells whose surprise or heat says something changed, and let everything else coast on the prediction. This generalizes the heat-gated OCR plan from Dec 9 from "pixels changed" to "meaning changed."

### 3.6 Reuse of other models' work
Plato's Key names "reusing each other's hidden states for cheaper inference" and latent communication as next directions **[paper]**. On the blackboard, any model's output can be written back into H through R_mᵀ and read by others without a text round trip **[inference]**. The dark-memory result (24.5% recovered) hints at a stranger use: a larger local donor could rescue a small sidecar's failed recall by swapping in a key, without fine-tuning **[paper, text only]**.

### 3.7 Where the efficiency does not hold
- **Frontier API models** expose no activations. For them, H only exists as typed readouts and retrieval. No rotation will change that.
- **Cross-modal rotations into LLM residual streams are untested.** Plato's Key is LLM→LLM. Platonic-JEPA's cross-modal maps are into a text-JEPA space, and its captioner needed a decoder trained to read that space **[paper]**. A vision vector rotated into Llama's layer 10 is an open experiment, not a result.
- **Small direct features win when you only need the current value.** Luminance, loudness and heat are computed exactly; the hub earns its place by forecasting, fusion, retrieval and surprise, as §14 of the Dec 9 plan said.

---

## 4. The ideal form: idiomatic integration with the daemon

### 4.1 Where it sits in the actor taxonomy
`vision.md` lists Ingress, Field, State, Perceptual Memory, Presence and Control actors, and says an agent is "one more Presence actor" **[code]**. The hub fits that taxonomy without a new kind of thing **[inference]**:

| Piece | Actor kind | What it is |
|---|---|---|
| View encoders (image crop encoder, text embedder, audio encoder) | Field | Frozen networks over Tier 2 products (atlas crops, word book). Heat-gated. |
| Rotation cards | Field | One GEMV per vector: ĥ = s·R(x − μ), truncated to the subscribed k. A compute shader. |
| Hub buffer `latent.hub` | State | A ring of hub slots on the GPU (layout below). Time-rectified like `QuietudeMemory`. |
| Tracker | State | Small predictor in H, conditioned on actions; prior, posterior, surprise per slot. |
| Probe bank | State | Named linear readouts with anchors (§4.4). The only thing that crosses a socket by default. |
| Hub log and index | Perceptual Memory | Low-rate hub vectors plus readouts, time-indexed, for retrieval and replay. |
| Auditor | Control | Deterministic checks (§6). Writes downgrades to the policy gate. |
| Agents, sidecar, Jetson models | Presence | Consumers through the interface ladder (§5). |

It keeps the two rules that hold today: **nothing dense crosses a socket**, and **a model never leases a Tier 1 buffer**. Hub vectors are a Tier 2 derived product, leased by name and generation like the crops in the Dec 9 lease note **[inference, from that note]**.

### 4.2 Hub slot layout (first cut)
```
struct HubSlot {            // one per (source, region, tick); GPU ring, generation-stamped
  u64  sampled_ns;          // ingress clock, as sampledNs elsewhere
  u32  generation;          // lease check
  u16  source_id;           // which view encoder / model produced it
  u16  k;                   // valid prefix length
  f32  u, v, w, h;          // region in output UV, or 0s for global
  u32  enc_version;         // encoder hash
  u32  card_version;        // rotation card hash
  u8   taint;               // tier of the content it was derived from (T0..T3, perception)
  u8   flags;               // predicted | observed | written-back-by-model
  f16  prior_err;           // tracker surprise for this slot, NaN until available
  f16  vec[256];            // whitened hub coordinates, PCA order
}
```
About 560 B per slot. `flags = written-back` marks a slot produced by a model's own hidden state (fellow-model output), which the auditor treats differently from sensor-derived slots.

### 4.3 Choosing the hub frame
Three options, in the order I would try them **[inference]**:
1. **Reference hub.** Pick one well-behaved space and rotate everyone into it: a text JEPA or sentence encoder for text, with the image encoder fitted to it on OCR↔crop pairs. Fast to stand up; the hub inherits that model's biases.
2. **Consensus hub.** Generalized Procrustes across all participating spaces (Plato's Key Fig. 6 asks exactly this question). More neutral; needs pairs that span several models at once.
3. **Trained hub.** Your own small good-view JEPA encoders (Platonic-JEPA recipe, LeWM-scale model, SIGReg or whitening) trained on the §3.4 pairs. Aligned by construction; the most work; the only option that is truly yours on mobile.

Start at 1, measure, move to 2 when a second model needs to write, move to 3 if the encoders become the bottleneck on Jetson or mobile.

### 4.4 Anchored axes: what makes the hub a contract
Rotations are orthogonal, so a probe direction learned in H is meaningful for every view rotated into H. That is the property to build on **[inference]**:
- **Anchor probes** read quantities the daemon computes exactly: heat, luma, text density, motion, focused window class, scroll offset. They are free labels and continuous drift detectors (§6.2).
- **Semantic probes** read things the daemon cannot compute directly: "this region is an error banner," "the user is reading this column," "this is a chart." These need labels or zero-shot text anchors through the text view.
- Consumers bind to **probe names and versions**, never to raw coordinates. A refit changes the card; the probe is re-validated, and its name survives.

### 4.5 The tracker
A LeWM-shaped predictor is the natural first tracker: small, end-to-end, AdaLN action conditioning **[paper]**. In the daemon, the "actions" that condition prediction are **[inference]**:
- compositor events (focus, open, close, move) from `socket2`,
- the person's physical input (T0) and scroll offsets,
- the presence layer's own manifestations (a highlight, the disc moving, speech starting).

Conditioning on the presence layer's own actions is what lets the tracker separate "the screen changed because we did something" from "the world changed," which matters both for surprise and for audit.

---

## 5. Interfaces: how other models touch the hub

### 5.1 The ladder (least access needed first)

| Rung | What the consumer gets | Who can use it | Trust and cost |
|---|---|---|---|
| **I0 Typed readouts** | Probe values with `sampledNs`, TTL, confidence, probe version | Everyone, including frontier APIs over MCP | Same JSON lines as today. Doubles as the audit view. |
| **I1 Retrieval** | "When / where was something like this": time and region handles plus readouts | Everyone | A query, not model access. Returns handles, never vectors, over sockets. |
| **I2 Hub lease** | A leased, generation-checked slice of `latent.hub`: chosen k prefix, region set, rate | Same-device consumers: view encoders, the sidecar if it shares the GPU, Jetson peers via dma-buf | Variable bandwidth lives here. Tier 2 rules apply. |
| **I3 Rotated activation write** | A hub vector rotated into the consumer's residual stream at layer ℓ (soft token, or key swap à la Plato's Key) | Open-weights local models (the LFM3 sidecar, Jetson models) | Closed form. Highest injection risk (§6.4). |
| **I4 State-conditioned gate** | A low-dimensional gate on a LoRA side path, driven by tracker state (SALM's ΔW = (α/r)·A·diag(tanh(Gz+c))·B) | Open-weights models you can export with a side path | The only true hypernetwork. Use only where behavior, not content, must change. |

And the write-back direction: any model with I3/I4 access can **publish** its own hidden state into H through R_mᵀ, flagged `written-back`. That is how "fellow model output" joins the blackboard as a latent rather than as text.

### 5.2 Rethinking the hypernetwork
Your proposal was a hypernetwork that tracks the latent and masks the outputs of pretrained models. Taking the evidence into account, I would split it **[inference]**:

1. **Tracking is filtering.** A recurrent predictor in H with a prior/posterior gap. Nothing about it needs to generate weights.
2. **Feeding a pretrained model is a rotation first.** Plato's Key found ridge, whitened maps and MLPs rarely beat a rotation plus scale, and that keeping the recipient's own scale mattered **[paper]**. So the first write path (I3) is closed form, fit per model, audited per card. A hypernetwork generating per-step weights would be a much larger, harder-to-audit object doing a job a rotation already does.
3. **The hypernetwork earns its place at the gate (I4)**, where the job is to change *how* a model behaves given state (tone, verbosity, which kind of proposal to favor), and the output is a few dozen gate values per site, not weights **[paper: SALM gate is 43 values per site]**.
4. **Masking is the safe output path, if it is monotone.** See 5.3.

### 5.3 The monotone mask
A learned component may shape what a model proposes. It may not widen what the policy allows. A mask satisfies that by construction when **[inference]**:
- the deterministic gate computes the **allowed set** A from tier, caps, and T0 state (as today);
- the learned mask produces m ∈ [0,1] over typed actions (or a logit bias over a schema-locked vocabulary);
- the applied mask is m′ = m ⊙ 1_A, and **the daemon verifies supp(m′) ⊆ A** before decoding.

That check is a set inclusion: constant time, deterministic, loggable. The learned part can be as clever as you like; it can only ever **remove** options. This is the cleanest form of "a learned component may only tighten," and it is where your hypernetwork-mask instinct fits the trust design without exception.

---

## 6. Can a quasi-deterministic layer audit it and feed the policy layer?

Yes, if the boundary is drawn in the right place.

### 6.1 The determinism boundary
- **Non-deterministic side:** encoders (floating-point kernels, driver differences, model versions) and anything that reads raw frames. Raw frames are ephemeral by design.
- **Deterministic side:** rotation cards, tracker, probes, mask check, auditor. Given the logged hub inputs, these are replayable. Use fp32 accumulation with fixed workgroup reduction order for the GEMVs and record tolerances; that gets "quasi-deterministic" to "replays within ε" **[inference]**.
- **What to log:** hub vectors at a low rate (and on surprise), card and encoder hashes, probe outputs, mask decisions, auditor verdicts. That is the "show why" log for latent influence, the same way the ledger is the log for T0 decisions.

### 6.2 What the auditor checks every tick (cheap)
| Check | How | Grounding |
|---|---|---|
| **View agreement** | For regions seen by two independent views (crop and OCR text), the residual ‖ĥ_A − ĥ_B‖ after rotation. High residual: that region's readouts are downgraded. | Thms 2–3: residual reflects kernel mismatch and nuisance **[paper]** |
| **Anchor calibration** | Anchor probes vs the exact values (heat, luma, focus class). A rising error means drift in an encoder or card. | Exact labels in the daemon **[code]** |
| **Surprise budget** | Rolling distribution of tracker error; spikes logged with what the presence layer did just before. | LeWM VoE **[paper]**; uncalibrated, so a trigger, not a verdict |
| **Lease and freshness** | Generation and `sampledNs` checks on every read. | Lease note **[inference]** |
| **Mask inclusion** | supp(m′) ⊆ A. | §5.3 |

### 6.3 What the auditor checks before promotion (expensive, offline)
- **Functional, not geometric, tests.** Plato's Key showed mKNN-chosen layers transfer only about two thirds as well **[paper]**. A card is promoted on held-out transfer of a task you care about (locate accuracy, next-region hit rate), never on similarity scores.
- **Compositional splits.** A COGITAO-style generator of synthetic UI scenes: known elements in new combinations, new themes, scales and densities. Probes and masks must pass held-out compositions, because in-domain scores can sit at 81–95% while OOD is near zero **[paper]**.
- **Canary swaps.** For I3 consumers, a fixed suite of rotated injections with known expected effects, run on every card change.

### 6.4 Taint: prompt injection in latent space
A hub vector derived from a web page or a PDF carries that content's intent. Rotated into a model's activations (I3), it skips every text filter the client or the MCP binding applies **[inference]**. So:
- every slot carries `taint` from its sources (perception-tier content is untrusted, as the Dec 9 plan already says for screen text);
- **I3/I4 writes from tainted slots never reach a model that can propose T2 actions** without the T0 gate in the loop;
- written-back slots inherit the taint of what the writing model read.

### 6.5 How audit feeds policy
The auditor writes into the policy gate on a **tighten-only lattice** **[inference]**:

`normal → readout downgraded → lease revoked → T0 confirmation required → tracker frozen`

It never moves a consumer up. Recovery (back to normal) happens only after the triggering check clears for a set window, or on a T0 action. This keeps the property the command-layer design already has: the learned system can make the daemon more careful, never less.

---

## 7. The time cone: what each integration phases in

Each phase has an entry condition, what it adds for agents and the person, and a kill test. Later phases assume earlier ones paid off. Order is by evidence and cost, not by excitement.

### Phase 0 — Measure and log (weeks)
- **Build:** the focus log and heat-as-shared-dependency work from Dec 9; log time-rectified pairs (crop ↔ OCR box, crop ↔ DOM text, pixels ↔ window class); one frozen image encoder and one text embedder on atlas crops behind a backend trait.
- **Capabilities:** none new for agents. Baselines: Markov next-app, direct-feature forecasts, string-match locate.
- **Kill:** if the frozen encoders can't run heat-gated within the frame budget on the Iris Xe reference, stop and fix the runtime (ncnn/MNN/TensorRT shim) first.

### Phase 1 — Read-only hub (weeks to a month)
- **Build:** reference hub (§4.3, option 1), k = 256; rotation cards for image and text views fit on logged pairs; `latent.hub` ring; anchor probes; view-agreement check.
- **Capabilities phased in:**
  - **Latent locate:** "highlight the chart about Q3" finds a region with no matching OCR string (icons, charts, images).
  - **I0 readouts and I1 retrieval** for every agent, including frontier models over MCP ("when did I last see this figure?").
  - **First audit view:** per-region agreement and anchor calibration.
- **Kill:** latent locate does not beat OCR string match on a held-out set of descriptions, or retrieval does not beat raw-feature search.

### Phase 2 — Tracker and surprise (a month)
- **Build:** LeWM-shaped predictor in H, conditioned on compositor events, T0 input and presence actions; prior/posterior per slot; surprise budget in the auditor.
- **Capabilities phased in:**
  - **Compute governor:** OCR, picture encoder and sidecar VLM run where surprise or heat says so.
  - **Anticipatory presence:** the disc yields before a predicted hot region; highlights pre-resolve on the predicted next region.
  - **Reflexes** from the multimodal-reflex plan get a learned trigger with a deterministic action.
- **Kill:** surprise is no better than a threshold on raw heat change at flagging marked events (window switch, modal pop, speaker change), or next-region forecasts don't beat the Markov plus heat baseline.

### Phase 3 — Variable-bandwidth leases and write-back (a month)
- **Build:** I2 leases on hub slices (k prefix × region × rate); written-back slots from the sidecar; taint propagation.
- **Capabilities phased in:**
  - **Shared perception between local models** without a text round trip; the sidecar reads the hub instead of re-describing the screen.
  - **Fellow-model output on the blackboard** as latents, readable by other actors.
  - **Per-consumer bandwidth tuning** measured against task accuracy.
- **Kill:** the sidecar's proposals don't improve (accept rate, edit distance to accepted) when given I2 hub context vs I0 readouts alone.

### Phase 4 — Self-supervised adaptation (background, ongoing)
- **Build:** 360°-JEPA-style adaptation from exact transforms (scroll offset, window move, compositor scale; camera pose on mobile), with valid-overlap masks; good-view training of a small own hub encoder (§4.3, option 3).
- **Capabilities phased in:** encoders stable under scroll, zoom and theme change; an own-weights hub that runs on Jetson and mobile; refits without new labels.
- **Kill:** adapted encoders don't reduce view-agreement residual or anchor error under transforms; adaptation steals frame budget it can't return.

### Phase 5 — Writes into open-weights models (a quarter)
- **Build:** I3 rotated activation writes into the LFM3 sidecar at a function-selected layer; the monotone mask on its schema-locked proposals; I4 gate only if I3 leaves a measured gap.
- **Capabilities phased in:**
  - **The sidecar "sees" the region** without tokenizing it.
  - **Dark-memory rescue** for the sidecar from a larger local donor (if one is on the box).
  - **Model swaps** by refitting a card.
- **Kill:** I3 writes don't beat I2 context fed as tokens, or canary swaps show unstable behavior across card refits.

### Phase 6 — Latent communication and the edge (longer arc)
- **Build:** consensus hub across sidecar, Jetson models and own encoders; ego pose as a hub view; agent-to-agent latent messages on the blackboard, each one probe-decodable and logged.
- **Capabilities phased in:** the `vision.md` long arc, where the registry is the substrate a model perceives and acts in. Devices become interchangeable views of one hub, and frontier models stay at I0/I1, which is fine.
- **Standing condition:** no latent message without a decodable summary in the log. If it can't be explained, it can't be acted on.

```
            now ──────────────────────────────────────────────────────▶
 Phase 0  ████ measure, log pairs, frozen encoders
 Phase 1     ██████ read-only hub, latent locate, I0/I1
 Phase 2          ██████ tracker, surprise, compute governor
 Phase 3                ██████ I2 leases, write-back, taint
 Phase 4             ░░░░░░░░░░░░░░░░░░░ background adaptation
 Phase 5                       ████████ I3 writes, monotone mask, (I4)
 Phase 6                                 ░░░░░░░░░ consensus hub, edge, latent comms
 Audit      ─────── grows with every phase; tighten-only throughout ───────
```

---

## 8. More applications worth brainstorming

- **Reading-position pacing.** Webcam + screen views in H to estimate which column the person is reading; the tour's speech slows or waits. A T0 click still decides.
- **Semantic dedupe of phrase flags** across sources: two sources saying the same thing land near each other in H.
- **"Why is this on screen?"** An I1 query that returns when and from which source a region's content first appeared.
- **Cross-device handoff.** Desktop and Jetson share H; a highlight made on one resolves on the other's view.
- **Attention-aware placement.** The disc's seat uses predicted attention, not only heat.
- **Model-agnostic memory.** The project store keeps hub vectors and probe readouts, so a later model inherits memory by fitting one card.
- **Explainable reflexes.** Each reflex logs the probe values that fired it, making the latent influence on presence inspectable by the person.

---

## 9. Open questions I'd settle first

1. **Which hub dimension?** 256 is Plato's Key's knee for LLM keys. Screen semantics may need fewer or more; sweep k on latent locate in Phase 1.
2. **Whitening vs SIGReg** for an own hub encoder: whitening has the theorem; SIGReg has the LeWM recipe but unproven uniqueness and observed collapse sensitivity **[paper]**.
3. **Can a vision vector be rotated usefully into an LLM's residual stream at all?** The single most important unknown for Phase 5. A small offline test on the sidecar settles it.
4. **Timestamp skew between views.** OCR lags the frame. Pairs must be matched by `sampledNs` with the word book's frame coherence, or they become bad views.
5. **Privacy of hub logs.** Hub vectors can leak content. Same rules as the Dec 9 plan: lock and private windows excluded, user pause/inspect/clear, never in the publish API without the gate.

---

## Sources
- Hazy Research, [Plato's Key](https://hazyresearch.stanford.edu/blog/2026-11-25-platos-key), Nov 25, 2026.
- Balestriero & LeCun, *Proving and Improving the Platonic Representation Hypothesis with JEPAs* (uploaded `platonic-jepa.pdf`; [arXiv:2610.39302](https://arxiv.org/abs/2610.39302)).
- *LeWorldModel: Stable End-to-End JEPA from Pixels* (uploaded `LeWorldModel.pdf`).
- *LLM-JEPA: Large Language Models Meet Joint Embedding Predictive Architectures* (uploaded `llm-jepa2025.pdf`).
- *360°-JEPA: Latent Prediction Is All You Need* (uploaded `LatentPredictionAllYouNeed.pdf`).
- *COGITAO: A Procedural and Object-Centric Framework to Evaluate Compositional and Systematic Generalization* (uploaded `compositional systemic generalization.pdf`).
- Repository: [pachakutech-situated-ai-presence-mcp](https://github.com/Pachakutech/pachakutech-situated-ai-presence-mcp), `master`: `docs/vision.md`, `docs/architecture.md`, `docs/control-surface.md`, `docs/plans/shared-latent-state-interface.md`, `daemon/src/actors/quietude.rs`, `daemon/src/overlay.rs`.
