# Why this exists

## The near-term thing: a body for a model on this machine

Today's models can talk, think and call local tools but have
no place on the compositor the user is looking at. They cannot
put a highlight on a sentence, interact with UI features, or each other.
The services that do put a figure on a camera and a screen ship their
own weights and their own account. A model whose weights you chose has
had no avatar--until this Situated Presence Renderer.

This runtime is open source, it runs locally, and the contract is one
any agent CLI already speaks: The MCP binding and
the presence daemon let a model hold a presence across a conversation
(`spawnPresence`, `addArtifact`) and act on the glass
(`manifestHighlight`, `animatePresence`, and a knowledge base tour).
Our first application for this runtime collects user decisions over
given knowledge bases, publishing the most recent logged decision in a
view on the session-local IPC surface and BibTeX artifacts.

This library places cloud and local LLMs in a common Presence layer
informed by sensory ingress(Perception), offloading and amortizing
costs at the edge/on prem GPU; these include avatar, speech,
fullscreen ocr, content highlighting, "memory" cataloguing, UI integration
and the recording of T0 user decisions.
A cursory evaluation of the token savings--in our opinion, the group
most resistant to the "bitter lesson" and well served by local processing--can
be found in [`frontier_token_savings.md`](frontier_token_savings.md)

A tour can be driven by the model in the conversation, by a citations
file with no model in the loop, or by the browser popup with a local
completion endpoint able to be satisfied by cloud or local model.
Those three starts are described in [`start_the_tour.md`](start_the_tour.md).
We call that local endpoint a 'sidecar process'. Sitting outside the daemon,
it interacts with the high-dimensional flow in the same manner as the cloud-based models:
through a policy/command layer and queryable memories/geometries.
This is a useful intermediate step we have arrived at--allowing for offline operation and
indirect but audited communication between models--but the truly exciting progress is in
the inclusion of greater intelligence within the daemon itself: Our OCR, avatar posing, presence expansion,
gaussian splatting and the UI heatmap operate as an asynchronous "blackboard"
of event-synchronized multi-rate GPU channels backed by a thin control contract.
Camera ego pose is the next of those channels, due to be opened as we expand to mobile.

## The longer arc: semantic interfaces are a bridge, not the destination

MCP, AppFunctions, App Intents — every agent-tooling standard shipping today,
including this one — works the same way: an agent describes an action in
words, matches it against a written schema, and a function runs. In that
translation step, the world gets flattened into language before an agent can
act on it, and what the agent "does" is a call to a named function, not an
act of perception. A manifestation is a perceptual contract: typed,
inspectable, and reviewable, over a high-dimensional representation of
the room.

That translation step is the contract that ships with this repo, but we see it as a bridge:
Contemporary research around world models that predict and act in
continuous, high-dimensional latent space — rather than a lossy text
description of the world — points at a different destination: models that
engage a perceptual substrate directly, the same shape as the sensory data
itself, instead of always going through a named function first. Yann LeCun's
post-Meta work on this (JEPA-style architectures) is the clearest public
articulation of that thesis, though the idea isn't his alone.

If that arrives on-device — and the trend in on-device model capability
suggests it will, on some timeline worth taking seriously — the actor
registry this daemon manages stops being "a set of functions to call" and
becomes the actual substrate the model perceives and acts within.
Manifestations, in that world, are less like an API and more like the
interface between a mind and a body. That's the long-term shape this is
built toward. The near-term shape — the one we are shipping now — is simpler
and doesn't require believing any of that to be useful: we are giving local
and cloud models a multimodal presence at the user interface today.

## No Mind: there is no agent in the middle

We use the term "No Mind"--無心--deliberately; it's a structural description
of this architecture, not a statement about consciousness or a metaphor for good UX.

To review the actor list this substrate is built from: Ingress actors (camera,
screen, microphone), Field actors (dense transforms over that data), State
actors (tracking, pose, salience), Perceptual Memory actors (what happened recently,
predictions, spatial anchors), Presence actors (what gets manifested) and
Control actors(actor management). An agent, in this architecture, is *one
more Presence actor in that list* — not a supervisor sitting above it, not a "mind" that owns or
mediates the substrate on everyone else's behalf. It reads from the same
shared state the other actors write to, and it manifests through the same
typed contract any other actor would. Remove the agent and the substrate
still exists and still holds state. Add a second agent and it doesn't
negotiate reality with the first one through some central controller — it
just perceives and acts in the same space, the way a second person walking
into a room doesn't need the first person's permission to see it.

The Perceptual Memory Actors--store what Quine would recognize as naturalist
knowledge and a user preference layer in durable, queryable models appropriate for
methodological behaviorism. Together with the Ingress Actors, they form
a Temporal Resource Ledger--the context in which other Actors form observations
and store feedback.

**Where the code is today.** The registry in `daemon/src/registry.rs`
is the shared state, in the daemon, on `presence.sock`, which accepts
more than one client. `command.sock` is the person's confirm and notes.
`sidecar.sock` is where a local model may draft. The binding connects
when the daemon is up (`src/daemonClient.ts`) and falls back to
`daemonStub.ts` otherwise. Caps still live in the per-session policy
gate, so two MCP processes do not yet share one budget. They do share
the body: the daemon has one, and the first live presence is given it.
The pipeline stays up after the smoke tick. The disc is on the
compositor, the screen and the webcam are imported, and speech plus the
`Point` clip are the motion. Screen text is a worker beside that
ingress. It posts one message of the words on the glass when the
recognizer finishes, and locate reads the latest complete message. The
present tick does not wait for it. A project of sources outlives a
restart. The hands on a highlight are the person's.
That behaviour is written in
[`situated-presence.md`](situated-presence.md) and
[`architecture.md`](architecture.md), not in this essay.
