**Pachakutech × NVIDIA ACE / Omniverse Integration Plans**  
*(Unidirectional first: Heatmap as Situated Stage + BYO Avatar Interface)*

The implementation game plan is [`stage_for_ace.md`](stage_for_ace.md). Tickets, acceptance ids, and commit titles live there. The phase sketch below stays the why. The game plan keeps the Gaussian on the layer-shell and publishes a snapshot the Omniverse peer reads.

### 1. Expected Benefits

**Shared benefits of the unidirectional approach**
- Preserve Pachakutech’s core strength: real-desktop situated intelligence (live capture, heat field, mark-driven pointing, MCP contract) while optionally gaining higher-fidelity bodies, faces, and rendering from ACE/Omniverse.
- Keep the local daemon lightweight and responsive. ACE microservices and Omniverse become an optional high-quality “body + stage” backend rather than a required rewrite.
- Create a clean separation of concerns: Pachakutech owns *where* and *what to attend to*; ACE/Omniverse owns *how the body looks and moves at higher fidelity*.
- Enable progressive adoption — users can stay on the default Gaussian presence forever, or opt into Omniverse rendering and ACE animation when desired.
- Future-proof the control surface. The existing pose channel, heat field, and mark data become a stable intermediate representation that other engines can consume.

**Heatmap → Omniverse specific benefits**
- Turns the “situated” property into a first-class digital twin. The heat field and highlights become visible, queryable geometry/textures inside a USD stage that ACE avatars can inhabit and orient toward.
- Allows ACE’s Animation Graph and look-at systems to react to the same attention map the local daemon already computes, without forcing bidirectional complexity.
- Opens richer visualization and debugging (heat as a heat-map material, mark boxes as world-space annotations, optional live desktop texture on a virtual screen plane).
- Creates a natural path for multi-presence or multi-user scenarios later, because the stage is no longer limited to a 220–330 px layer-shell disc.

**BYO Avatar specific benefits**
- Restores and formalizes the original project intent of a pluggable avatar body while keeping the current default (the MakeHuman-derived Gaussian presence) as the polished, zero-config option that “just looks cool.”
- Aligns directly with ACE’s existing custom-avatar / Avatar Configurator workflow (USD assets, Animation Graph variables, Audio2Face blendshape support).
- Lets users or downstream agents supply their own rigged character (GLB/USD/VRM-style or ACE-compatible) without breaking the MCP contract or the heat/mark logic.
- Separates “presence identity” from “rendering backend,” so the same spawn/highlight/speak tools work whether the body is the local Gaussian disc or an ACE-driven Omniverse character.

---

### 2. Plan A — Heatmap as Situated Omniverse Stage (Unidirectional)

**Goal**  
Export the live heat field, current marks/highlights, and optionally a downsampled desktop capture into an Omniverse USD stage so that an ACE-driven avatar can inhabit a digital twin of the user’s real screen attention landscape.

**High-level architecture**
```
Pachakutech daemon (source of truth)
  ├── heat field (luma + change bins)
  ├── active marks / highlight rectangles (UV + duration)
  ├── optional low-res desktop texture
  └── pose / seat / aim (already computed)
        │
        │  unidirectional publish (UDP / gRPC / shared memory / file / USD live)
        ▼
Omniverse stage (USD)
  ├── Virtual screen plane (world-space quad matching aspect ratio)
  ├── Heat texture / point cloud / material (updated every N frames)
  ├── Mark boxes / annotation prims
  └── ACE avatar root + Animation Graph
        │
        ▼
ACE Animation Graph + Audio2Face + Omniverse Renderer
  (position, look-at, gesture driven by heat/marks)
```

**Phased implementation**

**Phase 0 – Contract & data model (1–2 weeks)**
- Define a minimal “Situated Stage Snapshot” schema:
    - Heat field: low-resolution float grid or sparse hot/cold cells (UV space).
    - Marks: list of `{u, v, w, h, intensity, remaining_seconds}`.
    - Optional: seat UV, aim angle, current presence ID.
    - Timestamp + sequence number for freshness.
- Decide transport (start with periodic JSON/Protobuf over localhost UDP or a simple gRPC stream; later USD live or Nucleus if needed).

**Phase 1 – Omniverse receiver & visualization (2–3 weeks)**
- Create a minimal USD stage template with a screen plane.
- Write a small Omniverse extension or Python script that:
    - Listens for snapshots.
    - Updates a heat texture or procedural material on the screen plane.
    - Spawns/updates mark prims (transparent boxes or emissive quads).
- Verify that heat and marks appear correctly and update in real time.

**Phase 2 – ACE consumption (2–4 weeks)**
- Map heat-derived preferred seat → ACE `position_state` or continuous root transform.
- Map strongest mark / aim angle → Animation Graph look-at target or gesture variable.
- Optionally drive simple posture (Talking / Idle) from speech state.
- Keep Pachakutech’s local Gaussian presence as the default; Omniverse path is opt-in via config or MCP flag.

**Phase 3 – Polish & options**
- Configurable resolution / update rate of the heat field to balance bandwidth and fidelity.
- Optional live desktop texture (heavily downsampled or region-of-interest only).
- Debug visualization toggles inside Omniverse.
- Graceful degradation if Omniverse/ACE is not running.

**Success criteria**
- Heat field and marks appear in Omniverse within ~100–200 ms of local changes.
- ACE avatar naturally moves toward cold seats and orients toward active marks.
- Local daemon remains fully functional with zero Omniverse dependency.

---

### 3. Plan B — BYO Avatar Interface

**Goal**  
Formalize a clean “Bring Your Own Avatar” path so the presence body can be either the current default Gaussian MakeHuman proxy *or* a user/ACE-supplied character, while the situated logic (heat, marks, MCP tools) stays identical.

**Design principles**
- The default avatar remains first-class and zero-config (the current cool-looking Gaussian presence).
- BYO is additive, not a replacement of the existing pipeline.
- The control surface (pose channel: breath, gesture, jaw/yaw, seat, aim) stays the stable intermediate representation.
- ACE’s custom avatar / Animation Graph path is treated as one well-supported BYO backend.

**Proposed interface layers**

1. **Avatar Manifest / Bundle** (already partially present)
    - Extend `avatar_manifest.json` (or introduce a richer `presence_avatar.toml` / JSON schema) to describe:
        - Asset paths (GLB / USD / splatbind / textures).
        - Joint mapping or retargeting hints.
        - Supported channels (jaw, visemes, full blendshapes, root motion, etc.).
        - Backend hint (`local_gaussian` | `ace_omniverse` | `custom`).

2. **Runtime Avatar Provider abstraction**
    - Local Gaussian provider (current code path).
    - ACE/Omniverse provider that:
        - Loads or references an ACE-compatible USD character.
        - Receives the same pose/aim/seat/mark data.
        - Translates into Animation Graph variables + Audio2Face inputs.
    - Future providers can be added without touching the MCP surface.

3. **MCP / CLI surface (minimal change)**
    - `spawnPresence` gains optional `avatarBundle` or `avatarId` argument.
    - New tools or flags: `setAvatar`, `listAvailableAvatars`, `retireAvatar` (or reuse existing artifact-style lifecycle if appropriate).
    - Default behavior remains exactly as today when no avatar is specified.

4. **ACE alignment**
    - Document a recommended export path from ACE Avatar Configurator / custom USD into a Pachakutech-compatible bundle.
    - Provide a thin adapter that maps Pachakutech’s pose record → ACE animation data or Animation Graph variables.
    - Support the common case where the user supplies an ACE-ready character and wants the heat/mark logic to drive it inside Omniverse.

**Phased implementation**

**Phase 0 – Inventory & schema**
- Document the exact current default asset set and loading path.
- Design the extended manifest schema and the provider interface.

**Phase 1 – Local BYO (Gaussian / splat / simple GLB)**
- Allow loading an alternate local avatar bundle via environment variable or MCP argument.
- Keep the heat, mark, and gesture logic unchanged; only the mesh/splat reconstruction path switches.

**Phase 2 – ACE BYO provider**
- Implement the unidirectional adapter from Pachakutech pose/heat/marks → ACE Animation Graph + Audio2Face.
- Support selecting an ACE character at spawn time.
- Ensure the local Gaussian path remains the fallback and default.

**Phase 3 – Polish**
- Validation and fingerprinting of bundles (similar to current splatbind checks).
- Clear error messages when a BYO avatar lacks required channels (e.g., no jaw).
- Optional “preview in Omniverse” mode that still uses the local heat logic.

**Success criteria**
- Default experience is unchanged and still looks great.
- A user can point at an ACE-compatible character (or a local alternate bundle) and have the same `highlight` / `speak` / heat-driven seating behavior.
- Switching avatars does not require changes to agent-facing MCP tools beyond an optional parameter.

---

### Recommended Sequencing
1. Heatmap → Omniverse stage (Plan A) — highest leverage for the “situated” story and relatively self-contained.
2. Formalize the Avatar Provider + manifest (Plan B Phase 0–1).
3. ACE BYO provider that consumes both the pose channel *and* the situated stage.

This order keeps the unidirectional flow clean, reuses the same data contracts, and delivers visible value early while restoring the original BYO vision in a form that plays well with ACE.

The ticket order, and the places this sketch is tightened, are [`stage_for_ace.md`](stage_for_ace.md).

I can expand any section into more detailed technical specs (schemas, sequence diagrams, file layouts, or concrete adapter pseudocode) whenever you are ready.