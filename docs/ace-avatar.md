# An ACE avatar on the stage

The stage shows a character you already have as a USD file. Kit is the
program that opens that stage. Install Kit on a machine with an NVIDIA
GPU, open `omniverse/presence-stage/stage.usda`, and run
`snapshot.install()` from the Script Editor. This repository contains
no Kit application, and `presence-daemon` does not link Kit. The
commands are in
[`omniverse/presence-stage/README.md`](../omniverse/presence-stage/README.md).
A machine without Kit still runs
`python3 omniverse/presence-stage/test_snapshot.py`. That run checks
the payload rule. It does not draw the character.

## The file

`PRESENCE_ACE_USD` is the absolute path of a `.usd`, `.usda`, or
`.usdc`. Set it in the environment that launches Kit. On each apply
the peer makes that path the only payload of `/World/Avatar`. The mesh
stays in the file you named.

The stage and an ACE rig share one axis triple: Y up, X to the
avatar's left, Z forward, the same triple as `avatar_manifest.json`.
A Z-up export is corrected in your file before the variable is set.
The character keeps the pose it was exported in. A standing export is
a finished body for this stage. The desktop sit belongs to the
Gaussian rest pose. The file needs neither the `Point` clip nor the
181 MakeHuman joint names.

Unset, empty, or not a file, `/World/Avatar` stays empty. The plane
and the markers still move, and a missing file logs once. The daemon
never reads the variable. The Gaussian on the layer shell stays the
desktop body.

## The motions this stage can ask for

The peer writes four things. The character performs them when its own
Animation Graph is authored to read them.

| The peer writes | The graph uses it by |
| --- | --- |
| `/World/LookAtTarget` translation | Aiming at that prim. The target is the aim mark, or the seat when no mark is showing. |
| `/World/Seat` translation | A binding to that prim, when the body should stand on the disc. |
| `talking`, via `set_variable` | The bool, in Play, once `PRESENCE_ACE_SKEL` and `PRESENCE_ACE_VAR_TALKING` are set. The name is the bare string you set. |
| jaw, via `set_variable` | The float, 0 closed and 1 open, once `PRESENCE_ACE_VAR_JAW` is set. |

`gestureTheta` and `gestureYaw` are stored on `/World/Presence`. They
are the desktop `Point` clip's screen compass. The peer leaves them
off the skeleton.

The jaw number is the mouth clip the desktop body already uses. Piper
keeps the voice. The peer sends no audio and opens no
`AnimationDataService` stream.

With no graph, the character appears, and the plane, the marks,
`/World/LookAtTarget`, and `/World/Seat` still move. The body holds
the pose in the file.

A later ticket maps the desktop joints onto ACE's standard biped, and
takes up Audio2Face. Until that ticket the stage line carries no joint
array, and the 181 matrices stay in the desktop expand. The tickets
are [`plans/stage_for_ace.md`](plans/stage_for_ace.md).

## A file that already does this

No open repository ships a USD whose graph already reads those four
writes.

NVIDIA's public ACE repository is NIM samples, an Unreal sample, and
the Maya and Unreal Audio2Face plugins. Claire, Mark, and James are
Audio2Face face models. That repository ships no USD body.

NVIDIA's animation pipeline distributes a scene,
`nvidia/ace/default-avatar-scene`, for their Animation Graph
microservice and their renderer. That graph is postures, gestures,
positions, facial gestures, and Audio2Face-3D input. The microservice
writes poses onto `ACE_Animation_Target`. The variables it exposes are
`posture_state`, `gesture_state`, `facial_gesture_state`, and
`position_state`. An invisible generic humanoid drives the graph, and
a visible character is retargeted from that rig. Public USD Composer
does not include the pose-provider nodes that graph is configured
with, and NVIDIA describes a custom graph as unsupported. Setting
`PRESENCE_ACE_USD` to that scene shows their file on `/World/Avatar`.
Their graph keeps reading their four states. The note is
[Customizing the Default Animation Graph](https://archive.docs.nvidia.com/ace/animation-graph-microservice/latest/custom-animation-graph.html).

Their customization note starts from a template scene,
`Custom_Scene.usda`, opened in USD Composer. The example prim is
`Example_DELETE_THIS`. A replacement is a humanoid USD whose SkelRoot
is named `character`, with the retarget tags and the
`ACE_Animation_Target` clip their renderer expects. That scene is
their pipeline. The note is
[Custom Avatar](https://archive.docs.nvidia.com/ace/avatar-customization/latest/custom-avatar-creation.html).

Reallusion publishes Character Creator samples as USD for Omniverse.
Those files are their export. Wiring one of them to
`/World/LookAtTarget`, `/World/Seat`, and the two variable names is
the same authoring step as any other body.

The work between a mesh and a body that follows this stage is that
graph. The path in `PRESENCE_ACE_USD` is the step after the graph
exists.
