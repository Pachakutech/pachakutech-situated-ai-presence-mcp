# What the mouse plan changes

27 December 2026. Read against the tree on this date. Companion to [`mouse_on_the_glass.md`](mouse_on_the_glass.md). Not a ticket split. Four clumps of work are named at the end so a later split has a shape.

## The highlight

### What the daemon does

The color is one release. `switch_tint` in `daemon/src/task.rs` is the table:

| From | Gesture | Hand |
|---|---|---|
| Yellow | Short tap, under `LONG_TAP_MS` (500) | Green, accept |
| Green | Short tap | Yellow, skip |
| Yellow or green | Long tap | Red, deny |
| Red | Short tap or long tap | Yellow, skip |

`classify_tap` decides short or long from the two samples of one press. `apply_tint_sample` writes that hand on the release. A second short tap is another short tap. [`complete/hand_and_phrase.md`](complete/hand_and_phrase.md) says so, and `switch_tint` does not read `DOUBLE_CLICK_MS`.

`DOUBLE_CLICK_MS` is 250. `on_click` uses it to drop a repeated click on the old checkbox, yes, and no targets. The frame loop does not paint those targets. The tint path never consults the constant.

A return to yellow is one gesture. From green it is the short tap. From red it is either tap. That matches the belief that yellow is a single click, and it is why that click must not open the notes field: the gesture has no partner that would close it.

Green and red are one gesture too. A short tap on yellow already paints green. A long tap on yellow or green paints red. The tint has no double-click that marks either color. A quick second short tap on a highlight that just turned green paints yellow.

On this laptop a long press arrives as a double-click. [`complete/highlight_controls.md`](complete/highlight_controls.md) records that, and it is why the hover row gives deny and the note a single click. The two contacts are not paired. If both arrive as short taps, the color goes green and then yellow.

The notes field opens from the pad. `ControlRow::release` returns `OpenNote`, and `open_row_note` arms the note, loads `latest_revision`, and calls `open_editor`. The note hotkey arms a note the same way. A tint release does not. `open_editor` returns immediately when the row is down. Hover opens the row for `CONTROL_ROW_MS` (1000). `touch_reveal` opens it for a tap that arrived with the row down.

A click on the highlight is a tint sample even while the editor is open. The row surface takes the pointer only when the pointer is on the row (`overlay.rs`, the button handler). The second click of a double already reaches `apply_tint_sample`. Today that sample runs `switch_tint`.

While the editor is open it takes the keyboard. Escape closes it the way the back square does. A scroll closes it and writes the draft when the text changed.

### The distance

The behavior note assumes a double-click paints green and a double long-click paints red, because that is the hand Andrew has been using. The tree above still paints on one release. Whether a double-click on the glass already arrives as two tint samples, or the tint has to be taught the pair, is a later turn that watches the hand. This note does not watch one. Until that turn, the work below is what would make the daemon match the assumption.

- The first completed click of a pair opens the existing editor and writes no hand. If the row is down, the row opens first (`enter` or `touch_reveal`), then the same steps as the pad: arm the note, load `latest_revision`, `open_editor`. The field shows the stored note. It does not show the narration. That wish is the other note. If no second click arrives inside 250 ms, the field stays open and the color stays as it was.
- The second completed click, within `DOUBLE_CLICK_MS` (250) of the first, closes the editor and writes the hand. A pair of short clicks on yellow paints green. A double long-click on yellow or green paints red. The first click of that pair has already opened the field, so the flash is open then closed, and the color lands with the close.
- For 250 ms after that close, a click on the highlight does not open the editor. The closing click is inside that refusal.
- A single click that paints yellow does not open the editor. It also does not close a field a first click left open.
- Check, X, the pad, Escape, scroll, and the note's save cadence stay as they are.

`switch_tint` today would undo the mark: a second short tap on green paints yellow. The pair has to be recognized before that second release is classified on its own. `DOUBLE_CLICK_MS` already exists and the tint does not read it.

Two true long holds cannot form a pair inside 250 ms, because each hold is at least `LONG_TAP_MS` (500). The double long-click this note means is two contacts that fall inside 250 ms, which is how a long press arrives on this laptop. If the later look shows his two contacts further apart than 250 ms, the window is the number to lengthen. No measurement of that gap is in the tree.

Opening the field takes the keyboard, the same as opening it from the pad. A first click that never becomes a pair leaves it that way until back, Escape, scroll, or a later second click.

The work sits in `apply_tint_sample` (`daemon/src/task.rs`) and in `ControlRow` (`daemon/src/control_row.rs`): remember the first release, open the editor, and on the partner close it and write the hand. Tests belong beside `switch_tint_follows_the_three_conditions` and the editor tests.

## The heat

### What the daemon does

The heat shader scores the photograph: glyph, motion, color, edge. It has no pointer. `placement.rs` slides the layer toward the coolest neighborhood, a 269 px window (`NEIGHBOR_SIDE`) whose mean skips cells the disc square covers. Cooling argues for staying. The pointer is not one of the inputs.

The daemon hears the pointer on surfaces that own an input rectangle: the highlight, the hover row, and the document arrows. The disc sets an empty region (`overlay.rs`, the layer setup before `set_keyboard_interactivity`). The compositor delivers a click on the disc to the window underneath, and it delivers no motion for the rest of the desktop. A Wayland client is told the pointer where its input region contains the point.

### The distance

Warming the field, and noticing the pointer cross the circle, both need a screen position the daemon does not have. Ordinary clicks on the page still have to reach the page. This note does not pick the mechanism. An input rectangle the size of the screen would take those clicks. The disc's empty region is what preserves them today.

Once a position exists, the behavior in the plan is local to the heat values `placement` reads:

- Outside the circle, add warmth to cells within 80 px of the point, on top of the photograph. Eighty pixels is `LAG_PX` in `overlay_quad.frag` and two cells of `CELL_PX` (40) in `screen_heat.rs`. The disc edge is `DISC_PX` (220).
- Inside the circle (radius 110 at the layer's center), add none of that warmth. Placement does not retarget. The cells in the scored 269 px window are cooled so the current origin stays the cool seat. The interior of the disc square is already left out of `neighborhood_mean`, so the cool has to land on the ring that function actually averages.
- When the point leaves the circle, the cool-hold ends and the 80 px warmth is back. The rest of the heatmap can move the avatar again.

The write can be on the CPU after collect, into `grid.heat`, or in the shader once the shader has a point. The shader has no point today.

## The sphere

### What the daemon does

The gaussian splats are a range the overlay already draws. `set_splat_range` stores `splat_base` and `splat_count`, and `sprites.record` draws that range while `splat_count > 0`. The screen quad is the other draw, and the comment above it says the avatar occupies the layer and the quad is drawn only while no avatar splats are bound.

`daemon/shaders/overlay_quad.frag` is that quad: the crystal ball. It fisheyes the center square of the capture. Where that look would sample the disc itself, it draws a six-blade aperture. The opening follows the heat seat (`heat_cells[SEAT].luma`): a quiet seat is more open, a hot seat is stopped down. A yellow glow sits in the hole. [`complete/bubble_aperture.md`](complete/bubble_aperture.md) records the same split. A spawned presence keeps the gaussian figure, and the aperture is not on it. The hole itself is a yellow glow, `vec3(1.0, 0.66, 0.12)`. Its half-width follows the heat seat and is clamped between `0.11` and `0.55` in disc-local units. The housing sits at `0.97`, and the fragment discards past radius `1`. Nothing is drawn in the hole besides that glow.

`splat_disc.frag` mixes a sampled color toward chrome grey when a region is marked captured. That mix is a tint on the figure. It is not a sphere, and it is not the aperture.

The pose that crosses each tick is the record in [`../control-surface.md`](../control-surface.md). `AvatarExpand::record` host-writes 181 skin matrices, one morph weight, and a 40-byte push constant, then dispatches. `avatar_expand.comp` rebuilds every Gaussian on its deformed triangle into the dynamic splat buffer. The projector draws those finished splats. The rest mesh, the joint weights, and the splat colors reside on the device. The CPU owns the arrangement those matrices describe.

Nothing in the daemon or the nineteen tools is a thinking stream. Narration is the tour line. A note is the person's revision. Speech is the utterance already handed to the daemon.

The disc cannot receive the tap. The empty input region is the whole of its hit testing. At load `splat_count` is zero, so the quad is the face on screen. A spawned presence replaces that quad with the splat range. The overlay draws one of those two, and the comment above the quad says it is drawn only while no avatar splats are bound.

### The distance

The behavior note uses one pitch for the whole life of a body: load, the look-through, close, and a switch from one mesh to the next. The axis is east-west. The face that is leaving goes up and out over the top. The face that is arriving comes up from the bottom. A return retraces that arc. The note sets no duration and no angle on the roll.

A frame of that pitch shows both faces. The daemon face is the quad, the desktop fisheye and the six-blade aperture. The gaussian face is that avatar's splat range, `splat_base` through `splat_count`, each splat keeping its color and its place in the draw order. Today the overlay picks one draw. The roll needs both in the same frame, as two sides of one sphere.

At load the quad is showing. Spawning a presence turns the webcam on, rolls the desktop and the aperture up and out over the top, and rolls the gaussian ball up from the bottom. The ball wears the colors the appearance path already assigns to that avatar. Once the ball is the face in view, the splats travel out to the places the current mesh and pose give them.

Closing runs the same pitch backward, including a dismiss from the command line and a dismiss from the model. The splats return to a ball that keeps its texture, the ball goes down the way it came, and the daemon face rolls in from the top. When the camera closes is the webcam section.

Every roll of the aperture in from the top carries the yellow breather at the heat seat's breath. The hole is open on that glow during the roll. A dismiss nobody clicked as a request to see something settles there. One tap, while a presence owns the body and the splats are out in the pose, gathers them back into that textured ball and rolls the daemon face in from the top on the same yellow. That press is the disc's. The page underneath does not receive it. Motion for the warmth is the ingress above. Once the yellow is the face in view, a click on the avatar that asks to see something, and a click on the yellow while the daemon face is already showing, close the blades and open them out to the edge of the visible disc, past the `0.55` clamp. `aperture()` is evaluated in flat disc-local coordinates inside the self-copy; the desktop around it is the fisheye. The wide opening has to stay in that same ball distortion, so the blades at the rim still read as an iris on the sphere. While temporary running thoughts are displayed and available, the wide opening shows those thoughts. When they are not, and between turns, it shows the menu. The interior follows that state for as long as the wide iris is open. The blades stay on screen. No thought text arrives at the daemon today, so the words have to be handed in from whoever is already displaying them. The menu's drawing is unnamed. The gesture that returns a wide opening to the small glow, while the daemon face was already showing, is unnamed. Leaving the look from a click on the avatar rolls the aperture out over the top and brings the gaussian ball, still textured, back up from the bottom.

Switching bodies returns the current splats to a ball, rolls to the next mesh and its coloring, and lets that pose carry the splats out. A second avatar is another mesh and another coloring on the same bus.

The ball and the posed figure are two arrangements of the same samples, made on the CPU side of `AvatarExpand::record`. The pose step fills the 181 skin matrices either way, and the blend from one arrangement to the other is a blend of those two matrix sets before the write. The record that crosses stays the matrices, the morph weight, and the push constant. `avatar_expand.comp` keeps emitting finished splats on the triangles those matrices deform, and the projector keeps drawing them. The rest mesh stays on the device. This export's morph count is 0, so the morph weight is not the carrier. The expand remains the writer of the cloud. The push constant stays the ten uints in the control-surface note.

## The webcam

### What the daemon does

`webcam_dmabuf::spawn` starts with the overlay and shares `capture_enabled` with the screen-capture thread. The device is `PRESENCE_WEBCAM`, or `/dev/video0`. It asks for YUYV, exports three buffers, and the overlay imports them. [`complete/webcam_capture.md`](complete/webcam_capture.md) is that path. `appearance_sources` adds the webcam whenever a frame has been imported, after the desktop.

The camera closes in two cases. Another opener sets `YieldBusy`. A hidden session clears `capture_enabled`, the pump returns `YieldHidden`, and `release` does `STREAMOFF`, sends `Yielded`, waits until the GPU has destroyed the imports, then `VIDIOC_REQBUFS(0)`. While the session is visible the device stays open, including when the figure is sampling the desktop and the webcam frame is only sitting in the slot.

`capture_enabled` is one flag for both threads. Clearing it to free the camera would also stop the desktop photograph.

### The distance

The daemon face samples the desktop photograph. A gaussian face samples the camera, through the appearance path that already runs after the desktop. The daemon needs a subscriber count of its own, separate from `capture_enabled`, so the screen capture keeps running while the camera comes and goes.

Appearance takes a subscription when a gaussian face is about to color from the camera. That is the load, the ball coming back up from a look-through, and a switch onto the next mesh. It releases the subscription when the daemon face is the one showing. Zero subscribers runs the yield that already exists: stream off, drop the dma-buf imports, free the queue, and leave the device closed. A later subscriber opens the device the way the thread already opens on its next loop. A client of the daemon can hold a count of its own. No MCP tool is named for that. Screen capture stays on `capture_enabled`.

## Four clumps of work

These are the clumps a later split would cut. They are not commits.

1. **The double-click on the tint.** Treat two clicks inside 250 ms as the mark: the first opens the editor and writes no hand, the second closes it and paints green, or red when the pair is the long one. A single click paints yellow and leaves the field alone. Whether the running daemon already delivers that pair is a later turn. The row's pad, check, and X stay.
2. **The pointer in the heat.** Learn the pointer while the page keeps its clicks. Warm 80 px outside the circle. Inside the circle, add no warmth, do not retarget, and cool the scored neighborhood.
3. **The roll over the top.** One pitch for load, the look-through, close, and a switch. The leaving face goes up and out over the top, and the arriving face comes up from the bottom. Load turns the webcam on, rolls the daemon face out, rolls that avatar's gaussian ball up from the bottom, then moves the splats out to the current mesh and pose. Close reverses. A switch returns to a ball, rolls to the next mesh and its coloring, and lets that pose carry the splats out. The tap gathers a posed figure into a ball that keeps its texture and brings the daemon face in from the top. A command-line dismiss and a dismiss from the model use that same outro and settle on the yellow breath. Both faces share a frame while the sphere turns. The ball and the pose are two arrangements on the CPU side of `AvatarExpand::record`, and the expand keeps writing finished splats. Every aperture roll-in carries the yellow glow at the heat seat's breath. When the arrival is going to show thoughts or the menu, the blades then close and open to the rim, still warped with the ball. The wide interior is the running thoughts while they are displayed and available, and the menu while they are not.
4. **The webcam's subscribers.** A count beside `capture_enabled`. Appearance holds one while a gaussian face colors from the camera, and the load is one of those moments. It releases that hold on the daemon face. Zero runs the yield that already closes the device. A subscriber opens it again. The desktop capture stays up.
