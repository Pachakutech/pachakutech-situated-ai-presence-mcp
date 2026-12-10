# One latent state, several frozen models: an interface design

*Working draft. Grounded in LatentTrack (LT, arXiv 2602.00458) and Recursive State-Augmented Language Models (SALM, arXiv 2611.16375). Paper-backed claims are marked **[paper]**. Everything else is my design inference and is marked **[inference]** or **[untested]**.*

## 1. Summary

Both papers split the system into three parts: a state that is updated from observations, a write module that turns the state into a model adaptation, and a frozen predictor that consumes the adaptation. Only the write module touches a specific model. That makes a shared-state design plausible: **one state core (read, transition, belief over z) feeding several per-model write modules.**

The catch is that z has no built-in meaning. Its axes are whatever joint training made them. So sharing requires **fixing the meaning of z first**, then training each write module against that frozen z. The mock-state idea you proposed works only on that condition (section 5).

Nothing in either paper tests more than one backbone, any non-text modality, or mobile hardware. Sections 9 and 10 list what must be measured and what the appendices show; section 11 covers mobile activation access; section 12 maps this onto the presence layer.

## 2. Clarification: what the predictor runs on

The predictor takes x_t (plus visible context c_t in SALM) and returns a distribution over y_t. It never takes h_t or z_t as data input; z_t only configures it. y_t is unknown at predict time and enters later through the encoder into the state **[paper, Fig. 1 of SALM]**.

## 3. Architecture

```
 ingress signals ──▶ Read/Encode ──▶ e_t
                                      │
 z_t ──▶ Transition F (GRU) ◀─────────┘      state core (shared)
  │            └──▶ z_{t+1}  (point, or Gaussian belief / particles)
  │
  ├──▶ Write G_A ──▶ adaptation of frozen model A   (e.g. LLM)
  ├──▶ Write G_B ──▶ adaptation of frozen model B   (e.g. vision)
  └──▶ Write G_C ──▶ adaptation of frozen model C   (e.g. speech)
```

### Components and roles

| Component | Role | Shared? | Evidence |
|---|---|---|---|
| Read / encoder | Turns an observation into e_t | Shared only if inputs are normalized into one event format | SALM reads final-layer states of the frozen backbone; that is model-specific **[paper]** |
| Transition F | Combines z_t with e_t to give z_{t+1} (GRU in both papers) | Yes | **[paper]** |
| Belief head (stochastic) | Gives mean and log-std of a diagonal Gaussian over z; sampled by reparameterization | Yes | **[paper]**, 8-d in LT, 16-d in SALM stochastic experiments |
| Write module G | Maps z to an adaptation of one model | **No, one per client model** | "parameters shared across events; only its input, the state, changes" **[paper]** |
| Frozen client model | Predicts from x_t with the adaptation applied | Not part of the interface | **[paper]** |

### Why the write module is the right seam
- In SALM every arm shares read and transition and differs only in the write module. The comparison of seven write interfaces is therefore already a test of swappable writers over one state **[paper]**.
- The state transition must read the observation, or evidence cannot affect the state. An autonomous deterministic kernel makes the prediction independent of observations (SALM Proposition 2) **[paper]**. Any ingress path must therefore go through the transition, not only through a likelihood term.

## 4. Conditions the interface puts on client models

| Requirement | Why | Consequence |
|---|---|---|
| Weight or activation access at adaptation sites | The best interface (gated LoRA) adds a low-rank update to linear layers; soft prompts need embedding-level input | **Closed API-only models are out.** A text-only endpoint cannot accept a LoRA path or a soft prompt. **[inference]** |
| Differentiable forward and backward pass available at training time | Gradients flow from the output loss through the frozen model into the write module | Inference-only runtimes can host the result but cannot train it. Train off-device. **[inference]** |
| Layers where a low-rank side path can be inserted | ΔW = (α/r)·A·diag(tanh(Gz+c))·B **[paper, Eq. 15]** | Applies naturally to attention/MLP projections in transformers. Architectures without comparable linear projections need a different site choice. **[inference]** |
| Zero-initializable adaptation | SALM zero-initializes so the untrained model equals the base model **[paper]** | Gives a safe fallback: with the write module off, the client behaves exactly as shipped. |
| Frozen weights stay unmodified | The adaptation is additive | Compatible with signed or locked base models. **[inference]** |
| Quantized backbones | Not tested. A side path in higher precision beside quantized base weights is the likely route (as in common LoRA-on-quantized-model practice) | **[untested]** |
| Fused or compiled graphs (NPU, TensorRT-style) | The gate changes every step, so the update cannot be merged into W; it must run as a separate path: Bx, scale by g, then A | Extra cost r(d_in + d_out) per site per step, plus a graph that exposes the side path. **[inference, from Eq. 15]** |

Input-level interfaces (soft prompt, deep prompting) were competitive but less reliable than gated LoRA on seeds. FiLM and prefix tuning did poorly **[paper, Table 2]**. So models that only expose an embedding input are second-best, not excluded.

## 5. Training

### What the papers do
All read, transition and write parameters are trained jointly, end to end, with the backbone frozen. The state is never trained separately from the writer **[paper]**.

### Your proposal: train on a mock state, then transfer
The risk is that z's coordinates mean whatever joint training made them. A write module trained against an arbitrary dummy z learns a map the real transition does not produce. **[inference]** It works if z's semantics are anchored first. A staged plan:

1. **Define the contract.** Train a reference state core with one reference write module on synthetic episodes with known latent structure (SALM's hypothesis-code memory is the template). Add auxiliary supervision that pins z to known quantities. SALM already uses an exact-posterior auxiliary target for stochastic state, and decodes earlier attributes from z with probes **[paper]**.
2. **Freeze the state core.** Z is now the interface.
3. **Per client model**, train only its write module (A and B factors, gate maps) against the frozen z, using a mock stream drawn from the synthetic generator, then a short task-specific tune.
4. **Check alignment** with intervention tests like SALM's: zero the state and swap in another episode's state, and confirm performance drops to chance **[paper method]**.

Engineer cost per new client model: one training run of the write module (SALM's gated LoRA arm took about 0.9 CPU-hours per run on GPT-2 small, on a synthetic task) **[paper]**. Large models will cost far more **[untested]**.

Open risk: whether a single z of modest size can steer unrelated models (language, vision) usefully. The papers show neither.

## 6. Extending the history stage with other signals

Yes. h_t (LT) or z_{t+1} (SALM) is produced from an encoding e_t of the observation D_t, and D_t may be a singleton or a mini-batch, so the encoder is the place to add sources **[paper: LT Section 2.1; SALM Section 3.5 on chunking]**. Considerations **[inference]**:

- **Event format.** Each source needs an encoder into a common e_t space, with a source tag. Otherwise the transition cannot tell what it is reading.
- **Time.** Both papers use discrete steps. Asynchronous ingress needs time-delta inputs, or a rule that bins signals into steps. That matches your existing "time-rectified most recent output" convention.
- **Granularity.** SALM shows the encoding granularity changes what evidence the transition sees; it is a design choice, not a given.
- **Capacity.** SALM's state falls 20.9 points behind transcript reading at 32 hypotheses and loses unrepeated early clues beyond its training horizon **[paper]**. Adding sources increases the load on the same state.
- **Trust.** Ingress that moves z moves every client. In the presence layer the state is an untrusted influence, not a typed decision, so policy gating must stay on the actions the clients can take. For auditing, keep probe readouts of z (SALM decodes attributes from it) **[inference]**.

## 7. Benefits

- One belief serves several clients, so new evidence is processed once.
- Persistent state is small (64 numbers in SALM's main runs) and does not grow with history, versus a context or KV cache that does **[paper]**.
- Clients can be added without retraining the state core, if z is anchored (section 5).
- With stochastic state, K samples give K adapted models and a predictive mixture, which yields calibrated uncertainty **[paper]**.
- Zero-init writers give a clean fallback to the unmodified model.

## 8. Gated components and mobile / locked models

Why gated LoRA suits this **[paper, Table 2 and discussion]**:
- Most accurate (88.4±3.2%) and the only interface with no poorly trained seed (worst 84%). On a ten-seed, 512-episode check it reached 90.4±2.2% against 94.4±1.2% for a full-transcript LoRA, a 4.0-point gap.
- The directions (A, B) are ordinary shared parameters and the state picks only a bounded gate vector, "a smooth, low-dimensional and well-conditioned map". The authors say they did not run experiments isolating the cause.
- Generated LoRA, which synthesizes the factors from z, was less reliable (74.7±15.0%, worst seed 50%).

Implications for locked or mobile models **[inference]**:
- Adapter weights stay resident and only the gate vector changes per step. No weight swapping, unlike loading separate LoRAs.
- Per-step cost is the extra read pass over each observation, plus r(d_in + d_out) per adapted site. The paper notes SALM can be slower than reading a short transcript at short horizons (its Appendix B.4).
- The persistent per-user state is tiny and cheap to store.
- Training stays off-device; the device ships frozen base, trained A/B factors, gate maps, and the state core.

**Not shown anywhere:** mobile latency, power, quantized backbones, or any model larger than GPT-2 small (124M). Measured costs and the natural-language result are in section 10. Whether the gate-only update survives on a real device is untested.

## 9. Open questions and first experiments

1. **Two-writer test.** One frozen state core, two different small backbones (e.g. GPT-2 small plus another open model), same synthetic task. Does the second writer train against a frozen z without retraining the core?
2. **Anchoring test.** Compare a mock-state-trained writer with and without auxiliary anchoring of z.
3. **Quantized backbone.** Gated LoRA side path on an int8 or int4 base: accuracy and latency.
4. **Second source.** Add one ingress stream through a tagged encoder; measure interference against the single-source baseline.
5. **Capacity curve.** Repeat SALM's hypothesis sweep with a larger z to see whether the 32-hypothesis shortfall is a state-size effect.

## 10. Measured costs and limits from the LLM paper's appendices

All figures are from SALM's appendices, on GPT-2 small. Timings are CPU, float32, batch 1, four threads, seed-0 checkpoints, 32 test episodes **[paper, App. B.4, Table 7]**.

| Episode length T | SALM latency | Transcript baseline | SALM per-step | SALM state | Baseline KV cache |
|---|---|---|---|---|---|
| 4 | 640 ms | 78 ms | 138 ms | 3.3 KB | 3.1 MB |
| 8 | 768 ms | 121 ms | 90 ms | 3.3 KB | 6.0 MB |
| 16 | 1551 ms | 228 ms | 93 ms | 3.3 KB | 12.1 MB |

- SALM is **6.4 to 8.2 times slower** at these lengths. Every observation costs a full GPT-2 pass through the read encoder, and every prediction applies the generated adaptation.
- Its state is constant at 3.3 KB. The transcript's KV cache grows linearly. Peak process memory was about 1.04 to 1.05 GB for both, dominated by the shared frozen backbone. Longer horizons, batching and GPU were not measured.
- **Trainable parameters, gated LoRA arm (Table 5):** encoder 591,360; transition 160,128; write module 1,618,692; total 2,370,180. The read encoder and transition are identical across all arms, so they are the reusable state core, about 0.75M parameters here. The writer is about 1.6M.
- **Short-horizon limit (B.3):** trained on four turns and tested on longer episodes where the first clue is necessary, gated LoRA falls from 81.2% (n=4) to 64.6% (n=6), 61.5% (n=8), 55.7% (n=12), against 84.6% to 88.8% for full context. The ten-seed gap is -6.6 points at four turns and about -22 at six and eight. A state trained on short horizons does not hold early evidence over longer ones.
- **Natural language (App. E, labeled preliminary and not used to support any claim):** on MultiRC, SALM reached 63.5% accuracy and NLL 0.642 against 66.9% and 0.592 for full-context LoRA. Zeroing the state raised NLL to 1.016, but swapping in another passage's state changed NLL by only 0.002. So the state helped, but carried almost no passage-specific information. The authors say the mechanism is unestablished.

**Consequence for this design:** the evidence for the idea is strong on synthetic accumulate-and-recall tasks and weak on real language. A shared state should be tested first on structured, low-cardinality signals (decisions, categories, preferences), not free text.

## 11. Activation access on mobile

Short answer: **yes for models you ship yourself, essentially no for models the operating system owns.** And activation access is enough for the best interface in the paper.

**Gated LoRA needs activations, not weights.** The update is ΔW·x = (α/r)·A·diag(tanh(Gz + c))·B·x **[paper, Eq. 15]**. It uses the layer's *input* x and *adds* to the layer's *output*. It never reads W. So a runtime that lets you tap a projection's input and add to its output can run it, with A, B and the gate map shipped as your own tensors. The gate vector (43 numbers per site in the paper) is a small runtime input. **[inference, from the equation]**

| Mobile tier | Activation access | What the interface can do |
|---|---|---|
| **Model you bundle** (open weights through ExecuTorch, LiteRT, Core ML, llama.cpp, MLX) | Full, because you own the exported graph and can add ops at export | Gated LoRA side paths, soft prompts, and everything else in the paper. Caveats: NPUs run precompiled static graphs with a narrow operator and precision menu, so the side path must be expressible in what the target accelerator supports; one 2026 on-device report found a graph that ran correctly in PyTorch produced unusable integer outputs on device (ixi-sLM). Verify per target. |
| **Apple Foundation Models** (system model) | None found. Documented extension is a *LoRA adapter* trained offline with Apple's toolkit | Choose among static adapters. Each adapter is tied to one specific system-model version and needs a deployment entitlement, so you retrain per OS model version. A per-step gate on an adapter is not a documented feature **[I found no documentation of it]**. |
| **Android AICore / Gemini Nano** (system model) | None. Weights are not downloadable | AICore supports LoRA adapters, but the documentation I found shows them as task-specific, loaded on demand, not state-modulated. |
| **Frontier model over an API** | None | Text only. |

Two things follow:
1. **For OS-owned models, the state can only act at the prompt or by selecting among discrete adapters.** The first is the "decode z into text" route, which the paper did not study. The second makes the writer a *classifier over a bank of adapters* instead of a continuous gate, and I'd expect it to be much coarser. **[inference]**
2. **Reading activations is a separate need.** SALM's read encoder uses the frozen backbone's final-layer token states **[paper]**. If the host model doesn't expose them, the state core needs its own small encoder. That fits the design: the encoder is what you'd already normalize across sources.

Activation-level *write* interfaces did poorly in the paper (FiLM 46.6%, cross-attention 78.1% with a poorly trained seed at 34%), so do not read "activation access" as "use FiLM". The practical aim is activation *taps* at linear boundaries to run gated LoRA.

## 12. Mapping onto the presence layer

Based on your project notes (multimodal reflex, command layer, NVIDIA plans). All of this is **[inference]**.

| Presence-layer element | Role in the shared-state design |
|---|---|
| Rust daemon with event log (C2 ledger, C7 project store) | Natural home for the **state core** and the persisted z (3.3 KB-scale per project). Deterministic SALM state is a function of the logged events, so z can be replayed and audited from the append-only log. A stochastic state would need seeds logged too. |
| Phrase events: sidecar proposal, then viewed / approved / dismissed | A ready-made observation stream D_t = (x_t, y_t): x is what was proposed, y is what the user decided. The state would learn the user's preferences over time. |
| LFM3 sidecar (local, schema-locked JSON proposals) | First **write module** target, *if* you hold its weights or can tap its activations. Its output stays schema-locked, so the adaptation changes what it proposes, not the form. |
| Jetson-resident perception or speech models | Second and third write modules; each needs its own writer and a normalized event encoder for its modality. Time-rectified inputs (`sampledNs`, TTL) map onto the time-delta handling in section 6. |
| Frontier client LLM (API only) | **No writer possible.** It should see the state only through typed fields, such as probe readouts of z (decoded preference or context attributes) in the command layer, never as a raw vector. |
| Daemon gate, trust tiers, physical-click approval | **Unchanged and outside the learned system.** The state may shape proposals only. Your existing rule applies directly: a learned component may only tighten permissions, never widen them or veto. |

Rules this implies:
- **Only high-trust events train or move z as supervision.** A physical click is the authenticated signal. Perception-tier content (screen text, documents) may feed the encoder but should be tagged, so injected content cannot steer proposals toward approval.
- **z never feeds the gate.** The approval path stays deterministic and in the daemon.
- **Reset and inspect.** With an append-only log, "reset the state" and "show why the sidecar proposed this" are both operations over the log.

## 13. Sidecar (LFM3) as first writer: feasibility and a go/no-go test

### Feasibility (from Liquid AI's published model details)
- **Open weights, small enough.** LFM3-1.7B: 1.73B parameters, 24 layers (13 gated short-convolution, 5 sliding-window attention, 6 global attention), hidden size 2048, 256K context, about 1 GB at 4-bit. Open weights on Hugging Face, runnable through llama.cpp, MLX, ONNX and others ([Liquid AI](https://www.liquid.ai/blog/lfm3), [LFM3-1.7B docs](https://docs.liquid.ai/lfm/models/lfm3-1.7b), [SGLang cookbook](https://docs.sglang.io/cookbook/autoregressive/LiquidAI/LFM3)).
- **Weight access is not the issue, runtime control is.** You can train a gated-LoRA writer in PyTorch against the open weights. At deployment, the per-step gate must reach the side path. I did not verify whether llama.cpp can change per-component adapter scales between steps (its stock LoRA path applies a fixed scale per adapter). **[unverified]** MLX, ONNX Runtime or a custom runner give you the control directly.
- **Untested architecture.** SALM's write sites were GPT-2 attention projections. LFM3 is conv/attention hybrid; attention q/k/v/o projections and the conv blocks' input/output projections are the obvious sites, but nobody has tested gated LoRA on a conv-hybrid. **[inference]**
- **Output form.** The sidecar emits schema-locked JSON; the writer changes what it proposes, not the format. Training must keep JSON validity as a constraint. LFM3-1.7B "thinks by default", which adds tokens per call; the adapter is applied across them. **[inference]**
- **License.** LFM Open License v1.0 grants commercial use only to entities under a revenue threshold ($10M per the AI Wiki summary). Read the license text before building product on it. **[from a secondary source]**

### Does it earn its place? My honest read
The paper's evidence is thin for this particular use:
1. **Full-context beat the state in every test the paper ran** (about 4 points at four turns, about 22 at six to eight when the first clue mattered, and on MultiRC). The state's advantages were constant memory (3.3 KB against a growing cache) and uncertainty, and it was 6 to 8 times slower per episode.
2. **The sidecar already has a 256K context window and a doc map.** Memory growth, SALM's main selling point, is not binding for a sidecar that sees a project's ledger.
3. **Data is thin.** The paper's tasks used about 512 synthetic training episodes (MultiRC about 2,000 pairs). One user's approve and dismiss events will be far fewer than that. A synthetic pre-stage helps, but see the anchoring caveat in section 5.

So the state is not justified by "the sidecar needs memory". It is justified, if at all, by three things a prompt can't do: **(a)** carry high-rate sensory evidence that can't be put in context, **(b)** serve several models from one belief, **(c)** give calibrated uncertainty over hypotheses. Test those, not the sidecar's recall.

### Cheapest test ladder (stop at the first rung that fails to pay)
| Rung | What you build | Question answered | Kill criterion |
|---|---|---|---|
| 0 | Log what you already have: proposal, decision, time, source tier | Is there enough signal? | Under a few hundred decisions per user with no pattern in them: stop. |
| 1 | **Baselines, no latent:** (i) last-N decisions or a ledger summary in the sidecar prompt; (ii) a small preference model (logistic regression or bandit) on ledger features, passed in as typed fields | How much does ordinary memory already give? | If (i) or (ii) reaches the target, ship that. |
| 2 | **State core only, no writer:** train the encoder and GRU to predict the next user decision (or next-modality event). Probe z. | Does z carry structure the baselines lack? | z probes no better than baselines on held-out sessions: stop. This also tests "discover latent space across ingress" with no LFM3 changes. |
| 3 | **Writer on LFM3** (gated LoRA, state core frozen, zero-initialized) | Does steering the sidecar beat prompt injection of the same information? | Gain under your pre-set margin over rung 1 on held-out sessions, or worse JSON validity: stop. |
| 4 | Second writer (e.g. a vision or audio model) from the same z | Is the sharing real? | The second writer needs core retraining: the sharing claim fails. |

Rung 2 is where the question "is there a latent worth finding" gets answered, and it costs a small GRU, not a model change. Fix the target margin and held-out splits before you look at results, as the paper did.

### Recommendation
Use LFM3 as the *first writer* only after rungs 1 and 2 pass. If you want the sidecar to benefit sooner, the low-risk step is to feed it **typed probe readouts of the state** (for example "this user has dismissed 80% of table-cell highlights") in its prompt. That needs no weight or activation access, passes the daemon's trust rules unchanged, and doubles as the audit view from section 12.

## 14. Perceptual memory: a latent over high-rate sensory streams

*Added after discussion. Direction: project webcam, microphone, OCR and screen streams into one latent that predicts concrete values (volume, tone, luminance, screen activity) and serves other models. All of this section is design inference; none of it is tested in the papers.*

**Parked idea (worth keeping on its own):** user decisions in the research tour are weak training signal for prediction, but recording them and publishing them via API is valuable in itself, and UI-derived sentiment (approve, dismiss, dwell) could feed the sidecar as typed fields.

### What the papers contribute and what they don't
- **Useful:** the filtering half. A recurrent summary h_t, a prior over z_t before each frame and a posterior after it. The gap between them (KL, or prediction error) is a free **surprise** signal.
- **Not needed:** the hypernetwork writer. Consumers need z or named readouts, not weight generation.
- **Not tested:** the papers use low-rate synthetic or text events. High-rate video and audio streams are outside their evidence.

### Design
```
webcam ─▶ frozen vision encoder ─┐
mic ────▶ frozen audio encoder ──┼─▶ tagged event e_t ─▶ GRU filter ─▶ z_t (prior/posterior)
screen/OCR ─▶ text + change features ┘                        │
                                          readout heads (named, supervised): volume, luminance,
                                          screen activity, tone class, + surprise, + next-N-second forecasts
                                          embedding of z_t ─▶ vector store (queryable memory, with timestamps)
```

### Why concrete targets matter
- Volume (RMS), luminance (mean luma) and screen activity (frame difference) are **computable directly**. They are free labels: no human supervision, plenty of data, the opposite of sparse user decisions.
- They also **anchor z**. This is section 5's anchoring requirement in practice: named, auxiliary-supervised readouts give z's axes a contract that survives retraining and that other consumers can rely on.
- Tone needs labels or a pretrained classifier; treat it as the hardest target.
- Caveat: if you only need the *current* value, compute it directly and skip the latent. The latent earns its place by **forecasting** (next seconds), **surprise** (novelty against its own prediction), **fusion** across modalities and **retrieval** ("when did something like this happen").
- OCR is low-rate and semantic, so it is a different kind of input. Reduce it to features (text density, change rate, entity counts) or a text embedding rather than treating it as a continuous signal. I have not checked whether OCR currently reaches the ledger.

### Three ways other models can consume it (most robust first)
| Interface | Needs from the consumer | Notes |
|---|---|---|
| **Typed channels:** scalars plus surprise, with timestamp and TTL (matches `sampledNs`/`ttlMs` conventions) | Nothing; works for any model, including API-only | Start here. Also doubles as the audit view. |
| **Queryable memory:** z embeddings in a vector store, retrieved by similarity or time | A retrieval call, not model access | Gives the "perceptual memory" you described. |
| **Direct steering:** a writer per model (sections 3 and 11) | Weight or activation access | Last; only if the first two measurably fall short. |

### Rules
- Perception-derived values are untrusted-tier data. They may inform proposals and never feed the approval gate.
- Keep raw frames and audio in short ephemeral buffers; persist only latents and readouts, and treat latents as sensitive anyway because they can leak.
- Version the encoder. A retrained core changes z; consumers bind to named readouts, not raw z.
- Expect drift from lighting, mic gain and device changes; calibrate per device.

### Test plan and kill criteria
1. **Baseline:** direct features plus a simple forecaster (moving average or linear autoregression) for each readout.
2. **Latent:** frozen pretrained encoders plus a small GRU filter, trained self-supervised to predict next-step features. Compare forecasts of the next 1 to 30 seconds on held-out sessions. *Kill:* no gain over the baseline.
3. **Surprise:** does the surprise signal align with events you mark (a person entering, a window switch, a speaker change)? *Kill:* no better than a threshold on raw feature change.
4. **Retrieval:** for a set of hand-picked query moments, does similarity search on z find the right earlier moments better than raw-feature search? *Kill:* no.
5. Only after 2 to 4 pass, serve typed channels to a second consumer (for example the sidecar's prompt).

Open option: LFM3's own vision encoder (164M) and causal audio encoder are candidate frozen feature extractors, so the encoders could share the sidecar's backbone. I have not checked their exposed interfaces. **[inference]**

## 15. Daemon review, GPU OCR, and a contextual-prediction layer

*Grounded in a read of `daemon/` on `master` (screen_text.rs, screen_heat.rs and its shader, ingress/, overlay.rs, docs/architecture.md). Code facts are marked **[code]**; the rest is inference.*

### 15.1 What the daemon already gives this design
- **[code]** The daemon owns a **Vulkan** device (`ash`), not CUDA. The reference run is an Intel Iris Xe. Screen frames arrive as dma-bufs imported into Vulkan images, and the webcam's YUYV buffers are exported as dma-bufs with no steady-state CPU read.
- **[code]** `screen_heat.comp` already computes, per 40 px cell on the GPU: text-ness, edges, chroma spread, motion, and "letters changing in a cell that already looks like text". Only cell heats return to the CPU.
- **[code]** `screen_patch.comp` already copies screen rectangles into an atlas on the GPU, with a webcam source as well.
- **[code]** The daemon already reads Hyprland's `socket2` event stream (`openwindow`, `closewindow`, lock events) for session state.
- **[code]** There is no microphone actor and no ML runtime in the daemon. Piper is an external process.
- **[code]** OCR (`screen_text.rs`) is a separate thread. It takes a **second** shared-memory screencopy (CPU readback) of the whole screen, writes `frame.ppm` to the temp dir, spawns `tesseract --psm 3 tsv`, parses the TSV and posts a frame-coherent column message with an 8 s TTL.

### 15.2 OCR feedback
1. **Gate OCR with the heat grid before porting it.** The shader already knows which cells hold changing text. Today every pass reads the whole frame. Run recognition only on changed regions and merge results into a persistent word book. This helps Tesseract today and is the largest saving on any backend. **[inference]**
2. **The frame is already on the GPU.** The OCR thread repeats a capture the overlay holds as an imported Vulkan image. A GPU path should read that image, not a second copy.
3. **Target Vulkan, not CUDA.** TensorRT-based OCR servers are NVIDIA-only. Your reference hardware is Intel, and Android is Vulkan. iOS is not (Metal or Core ML), so an iOS port needs its own backend whatever you choose now. Jetson fits either route.
4. **Models.** The non-VLM engines now share the PP-OCRv6 detector and recognizer family (Apache-2.0; the tiny pair is about 1.9 MB and 4.5 MB per [textdet.com](https://textdet.com/guides/open-source-ocr)). Small CNNs with a CTC head suit clean rendered screen text. I found no UI-text benchmark, so test them on your own screenshots, including small fonts and dark themes, against Tesseract.
5. **Vulkan runtimes I found (all young, check each):**
   - **ncnn** (Tencent), with a Vulkan backend. [VulkanOCR](https://githubhelp.com/geraldo-netto/VulkanOCR) runs PP-OCRv6 on it. Its accuracy and latency claims are self-reported by a small project.
   - **[RapidOCRLite](https://github.com/RapidAI/RapidOCRLite)**: C++ interpreter for PP-OCRv6 with optional Vulkan compute, no ONNX Runtime dependency, CPU, hybrid or Vulkan modes. Wheels are CPU-only; Vulkan needs a source build.
   - **MNN** has a Rust crate with a C API ([ocr-rs](https://github.com/zibo-chen/ocr-rs)); I did not check its GPU path.
   - **Vision-language OCR** (PaddleOCR-VL and similar) tops the document leaderboards, but it can hallucinate. Your locate path places highlights from word boxes, so a hallucinated word is a worse failure than a missed one. Use it, if at all, as a second pass on hard regions.
6. **Keep the seam.** `ocr_frame` returns a `Reading`. Put a backend trait behind it: Tesseract stays as the fallback, and the new engine becomes a second implementation. Add an `engine` field, and normalize confidence (Tesseract is 0 to 100; PP-OCR scores are 0 to 1).
7. **Unknown to probe first (like your Jetson import probe):** whether a second runtime's Vulkan device can share memory with the daemon's. If not, the realistic design is: heat shader marks dirty cells, a compute pass crops and normalizes them into the atlas, a **small** readback hands only those crops to the recognizer. That is still far cheaper than a full-frame PPM plus a process spawn.

### 15.3 The third layer: contextual prediction
Layers as I read your proposal: (1) raw signal readouts (heat, luminance, loudness); (2) meaning actors (OCR, picture identification); (3) a behavioral or contextual predictor ("the tool the person will look for next").

- **Your label problem is already solved.** The `socket2` stream you already read also carries focus and workspace changes (I expect an `activewindow` event; not in the code you have today, so verify). Every focus change is a free, timestamped, labeled "next tool" example. The earlier worry about too few events does not apply to this target. **[inference]**
- **Beat a plain sequence model first.** App switching is highly sequential. An order-k Markov model over recent focused apps, plus time of day, is the baseline. The question for layers 1 and 2 is the **lift** they add: top-3 next-app accuracy with OCR keywords, picture embeddings and activity added, against the Markov baseline, on held-out days. No lift, no layer. **[inference]**
- **"Identify pictures":** use an open-vocabulary image embedding model (a small CLIP-family encoder) on picture regions, not a fixed classifier. It gives vectors for retrieval and zero-shot labels from text ("a terminal", "a PDF viewer"). The heat shader's chroma-spread and low text-ness cells already propose picture regions for free. Window class from the compositor is cheaper and more reliable than any pixel classifier for "which app", so use pixels for what the compositor cannot say (what is inside the window).
- **Where the latent filter fits:** a small GRU over the fused event stream (focus events, OCR keyword embeddings, picture embeddings, activity), with the prior/posterior gap as a surprise signal. Add it after the Markov baseline, not before.
- **Privacy changes character here.** The current 8 s TTL is a quiet privacy property. A queryable memory of everything on screen is a different artifact: store keyword and embedding summaries only, never frames or full text; exclude lock, password and private-window states; give the user pause, inspect and clear controls; and keep it out of the publish API unless the policy gate allows it. The disc is already blanked in OCR copies, which is the right instinct.

### 15.4 One solution for several networks on a common signal
What can be shared, and what cannot:
- **Shareable:** capture and dma-buf import; the heat-grid dirty-region detector; the atlas that crops and normalizes tiles; one inference runtime and memory pool; one scheduler with priorities and a frame budget; the output contract (typed channels with `sampledNs` and TTL).
- **Not shareable:** a single trunk. OCR needs native-resolution crops of text. Picture identification wants a downscaled scene or crop. A text recognizer's features do not make a good image embedding. So "one backbone, many heads" fits at most the picture-side models.
- **Practical consolidation:** one runtime (ncnn or MNN, both with Vulkan backends and mobile reach) hosting the text detector, the text recognizer and a small image encoder, all fed from one tile atlas. I did not find a mature Vulkan provider in ONNX Runtime; check before committing to it.
- **The sidecar as the heavyweight, on demand.** LFM3-VL-2B (1.9B, with a 164M vision encoder) can describe or identify a region when asked, but it is too slow and too prone to invent for a continuous actor. Keep it as the "look at this region" tool the sidecar calls, with the CNN path doing the always-on work.

### 15.5 Suggested order
1. Measure: the log line `[screen-text] n words in ms` already gives the current OCR cost. If it is about a second on your multicore CPU, GPU buys power and mobile readiness more than latency.
2. Heat-gated regional OCR on Tesseract behind a backend trait.
3. Spike one Vulkan runtime on PP-OCRv6 over crops from the atlas; compare against Tesseract on your own screenshots.
4. Log focus events with context features and run the Markov baseline.
5. Only then add picture embeddings and the latent filter, with kill criteria as in section 14.

## Sources
- Haq, O. *LatentTrack: Sequential Weight Generation via Latent Filtering*, arXiv:2602.00458 (uploaded LT-first.pdf).
- Haq, O. *Recursive State-Augmented Language Models*, arXiv:2611.16375v2 (uploaded LT-LLMs.pdf), including Appendices B and E.
- Apple, [Foundation Models adapter training](https://developer.apple.com/cn/apple-intelligence/foundation-models-adapter/): per-OS-model-version adapters, deployment entitlement.
- [Gemini Nano, AI Wiki](https://aiwiki.ai/wiki/gemini_nano): no public weights; AICore LoRA adapters.
- [ixi-sLM, arXiv 2610.19382](https://arxiv.org/html/2610.19382v1): NPU static-graph constraints.
- Liquid AI: [LFM3 announcement](https://www.liquid.ai/blog/lfm3), [LFM3-1.7B model page](https://docs.liquid.ai/lfm/models/lfm3-1.7b), [SGLang LFM3 cookbook](https://docs.sglang.io/cookbook/autoregressive/LiquidAI/LFM3), [AI Wiki on LFM3](https://aiwiki.ai/wiki/lfm3) (license summary).
- Daemon source read: `Pachakutech/pachakutech-situated-ai-presence-mcp`, `daemon/` on `master` (screen_text.rs, screen_heat.rs, shaders/screen_heat.comp, ingress/, overlay.rs, docs/architecture.md).
- OCR landscape: [textdet.com open-source OCR guide](https://textdet.com/guides/open-source-ocr), [OCR-Master-Guide](https://github.com/Ringmast4r/OCR-Master-Guide), [RapidOCRLite](https://github.com/RapidAI/RapidOCRLite), [VulkanOCR](https://githubhelp.com/geraldo-netto/VulkanOCR), [ocr-rs](https://github.com/zibo-chen/ocr-rs).
- Presence-layer notes: command layer, multimodal reflex, NVIDIA integration (internal memory files).
- Platform facts (Apple, Android) come from web sources I did not verify against vendor docs beyond the Apple toolkit page; treat as indicative.
