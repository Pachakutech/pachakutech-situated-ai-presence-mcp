# Why this exists

## The near-term thing: a body for a model on this machine

A model running on this machine can talk, and it can call tools. It has
no place on the compositor the person is already looking at. It cannot
put a mark on a sentence, turn toward that mark, or speak in the room.
The services that do put a figure on a camera and a screen ship their
own weights and their own account. A model whose weights you chose has
had nowhere to stand.

This repository is that place. It is open source, it runs locally, and
the contract is one any agent CLI already speaks. The MCP binding and
the presence daemon let a model hold a presence across a conversation
(`spawnPresence`, `addArtifact`) and act on the glass
(`manifestHighlight`, `animatePresence`, and a tour of the pages it
cited). The people it is for are the ones already running models on
hardware they control.

A tour can be driven by the model in the conversation, by a citations
file with no model in the loop, or by the browser popup with a local
completion endpoint. Those three starts are
[`start_the_tour.md`](start_the_tour.md). The local endpoint is a
sidecar process. The daemon does not call it, and the sidecar does not
hold the body.

## The longer arc: semantic interfaces are a bridge, not the destination

MCP, AppFunctions, App Intents — every agent-tooling standard shipping today,
including this one — works the same way: an agent describes an action in
words, matches it against a written schema, and a function runs. In that
translation step, the world gets flattened into language before an agent can
act on it, and what the agent "does" is a call to a named function, not an
act of perception. A manifestation is a perceptual contract: typed,
inspectable, and reviewable, over a high-dimensional representation of
the room.

That translation step is the contract that ships, and it is a bridge toward a later one.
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
built toward. The near-term shape — the one worth shipping now — is simpler
and doesn't require believing any of that to be useful: give local models a
body, today, with the plainest, most inspectable contract available.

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
