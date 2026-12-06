# Jetson Integration for Pachakutech Presence

The implementation game plan is [`greet_the_jetsons.md`](greet_the_jetsons.md). Tickets, acceptance ids, and commit titles live there. The directory sketch further down stays a sketch of the seams. The game plan keeps the code in the tree that already exists.

## Why Jetson

Presence already matches how Jetson is meant to be used: zero-copy buffers, GPU-resident work, async perception, and a thin agent-facing contract. Integrating JetPack does not change the MCP tools or the Unix-socket protocol. It adds a high-performance edge target and forces cleaner seams around ingress and perception—seams that every other platform will reuse later. How a phone or a Mac would reuse them is [`migration_to_mobile_and_mac.md`](migration_to_mobile_and_mac.md).

## Benefits
Jetson is a strong reason to treat the blackboard as a multi-producer substrate — some producers in-process (V4L2/Argus, VPI), some optional out-of-process (TensorRT helper, DeepStream) — all posting the same channel shapes over a narrow socket (or shared-memory + socket control), never shipping the frame.

### Performance and power

- **Hardware camera path** — Argus / NvBufSurface / VIC can feed frames with far less CPU copy than generic V4L2 + userspace convert. That matters on Orin-class power budgets.
- **Offload CV off the main GPU** — VPI can run preprocess, heat-related transforms, and “page settled” cues on PVA / VIC / OFA while Vulkan keeps avatar expand and projection.
- **TensorRT for locate-quality perception** — Small detectors or text-spotters can post the same blackboard columns (`text`, `x`, `y`, `w`, `h`, `conf`) faster and more stably than CPU Tesseract alone, without changing `highlight-and-speak` or `locateScreenRegion`.

### Architecture quality

- **Explicit ingress backends** — Jetson’s Multimedia stack is different enough that a shared `IngressBackend` (and later perception providers) stops being optional. Screen, camera, and future mics all become interchangeable implementations behind one contract.
- **Messages still describe, not carry** — Dense frames stay inside the daemon (or a peer). Agents keep seeing IDs, UV boxes, and status JSON. Jetson strengthens the existing split rather than punching holes in it.
- **One body, better senses** — The control surface (pose, jaw, highlights, speak) stays the same; only how the glass and camera enter the substrate improves.

### Product and deployment

- **Real edge target** — Desktop x86_64 remains the primary dev machine; Jetson becomes the natural “presence at the edge” box (kiosk, robot head, lab appliance, local agent node).
- **Doctor and packaging** — Detect JetPack, Argus devices, VPI/TRT, and Vulkan external-memory support so install failures are actionable.
- **Room for peers** — DeepStream or Platform Services can later publish tracks/boxes into the same blackboard without owning manifestation.

### What you deliberately do *not* gain by over-coupling

- Replacing the MCP binding with Jetson services
- Rewriting splat expand/projection in DeepStream
- Assuming Hyprland layer-shell works unchanged on every Jetson desktop image

Keep manifestation in the daemon; use Jetson for capture, accelerate perception, and optionally host heavy vision peers.

---

## General plan

### Principles

1. **MCP and socket kinds stay stable** — No tool schema churn for the first Jetson milestone.
2. **Platform code lives behind traits** — Ingress and perception are selected by probe + env/feature flags.
3. **Blackboard shape is the API** — Providers may change; the coherent message columns do not.
4. **x86 CI stays free of JetPack** — Optional Cargo features; runtime paths degrade cleanly when Jetson libs are absent.

### Phase 0 — Foundations (any machine)

- Introduce thin traits (names illustrative):
    - `IngressBackend` — camera / screen frame → Vulkan-importable image or existing billboard path
    - `ScreenTextProvider` / `HeatFieldProvider` — post existing channel messages
    - (Later) `CompositorBackend` — layer surface + capture policy
- Move current `screen_wlr` and `webcam_v4l2` behind those traits without behavior change.
- Document env knobs, e.g. `PRESENCE_CAMERA=v4l2|argus`, `PRESENCE_SCREEN_TEXT=tesseract|trt|vpi`.

This is the “refactor all supported ingress through such sockets/backends” step; Jetson is the first *new* implementation that forces the abstraction to be real.

### Phase 1 — Prove the body on Jetson

- Native or cross **aarch64** daemon build; stage under something like `native/linux-aarch64`.
- Vulkan smoke: avatar expand + projection + disc present on a supported display path.
- Extend `presence doctor` for `/etc/nv_tegra_release`, CUDA/Vulkan, and external-memory probes.

**Exit criteria:** Spawn, breathe/point, speak path, retire on a Jetson board with the existing GLB/splatbind assets.

### Phase 2 — Jetson camera ingress

- Implement `webcam_argus` (or NvBuf-backed V4L2) → same Vulkan import path used today.
- Prefer zero-copy; fall back to copy only when modifiers/interop fail.
- Optional VIC convert/scale so shaders see a stable format.

**Exit criteria:** Webcam colors the body (or billboard ingress) under `PRESENCE_CAMERA=argus` without MCP changes.

### Phase 3 — Accelerated perception workers

- **VPI path:** preprocess + helpers (rescale, denoise, settle detection) feeding heat and/or OCR front-end.
- **TensorRT path (optional parallel):** post screen-text (or region proposals) in the **same** message schema as Tesseract.
- Keep the present loop non-blocking; workers remain async channels.

**Exit criteria:** `locate` / `highlight-and-speak` work with Jetson providers selected; quality/latency measurable against Tesseract baseline.

### Phase 4 — Compositor / capture on device

- Assess Weston vs GNOME Wayland vs DRM-centric embeds for the target image.
- Implement the minimum `CompositorBackend` that can host the disc + tint (layer-shell if available; otherwise an agreed overlay strategy).
- Screen capture path that does not assume wlroots-only protocols.

**Exit criteria:** Full “mark the glass + speak through the body” loop on the chosen Jetson desktop/embed configuration.

### Phase 5 — Optional perception peers

- DeepStream (or Platform Services) as a **peer** writing boxes/tracks into ledger or blackboard channels.
- Presence remains manifestation + registry; peers remain perception.

---

## Interface sketch (daemon-centric)

```text
daemon/
  ingress/
    mod.rs              # IngressBackend, shared billboard helpers
    screen_wlr.rs       # existing desktop path
    webcam_v4l2.rs      # existing
    webcam_argus.rs     # Jetson
  perception/
    screen_text.rs      # trait → blackboard columns
    tesseract.rs
    jetson_vpi.rs       # optional
    jetson_trt.rs       # optional
  compositor/
    layer_wlr.rs
    layer_jetson.rs     # when needed
```

Selection order: explicit env → runtime probe → safe default (current desktop stack).

---

## Success metrics

| Area | Signal |
|------|--------|
| Compatibility | Same MCP tools and CLI flows on x86 and Jetson |
| Latency | Locate + highlight path improved or equal under Jetson providers |
| CPU | Lower userspace copy on camera path vs generic V4L2 |
| Structure | No `#ifdef` sprawl; new ingress = new backend file |
| Operability | `presence doctor` explains missing JetPack pieces |

---

## Near-term sequencing

1. Trait-wrap existing ingress (no user-visible change).
2. aarch64 + Vulkan avatar on Jetson.
3. Argus/NvBuf camera backend.
4. VPI and/or TensorRT screen-text provider.
5. Compositor backend for the target Jetson image.
6. Optional DeepStream peer.

That order delivers visible wins early (body on device, better camera), uses Jetson to justify the ingress/perception refactor, and leaves the agent contract untouched. The ticket order, and the places this sketch is tightened, are [`greet_the_jetsons.md`](greet_the_jetsons.md).