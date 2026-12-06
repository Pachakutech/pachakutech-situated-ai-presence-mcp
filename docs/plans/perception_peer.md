# A perception peer for the page

5 December 2026. Not started. The reply a reader posts, sized for the text this desktop already measured, and the two computers that can produce it. One is Tesseract in its own process. The other is a GPU kernel that scores the pixels. They share the columns and the size bar. They do not share the arithmetic. G6 in [`greet_the_jetsons.md`](greet_the_jetsons.md) is where a peer was left until a model and a socket had names. This note names the message, the size bar, and which computer pays. It does not name the weights, and it does not give the socket a filename. Tesseract inside the daemon stays the default.

## The job

`screen-text` takes one shared-memory copy of the output and posts one `Reading`: equal columns `text`, `x`, `y`, `w`, `h`, `conf`, the capture's `width` and `height`, and `workedMs`. Locate paints a bar from those rectangles. A transcript with no rectangles cannot place one.

The live reader is `tesseract --psm 3 tsv` on that whole frame, with no `--dpi`. `MIN_GAP` is 100 ms. `MAX_AGE` is 8 s. A page-mode pass on the measured 1920×1080 frame took 2.7 s, so the gap does not sleep and one core stays in the recognizer. `PRESENCE_SCREEN_TEXT` unset selects that reader. `trt` is the other name, and until that engine exists the thread still constructs Tesseract.

The sidecar is a different job. `sidecar.sock` carries a JSON draft. The completion is one HTTP chat, and the plan for this machine starts `llama-server` at `-ngl 0`. `PRESENCE_LFM3_VISION` is a doctor flag. The crop path caps the long side at 1024. None of that is a page of word boxes.

## The size we already measured

The mis-configuration was `--psm 6` on the full frame, which tells Tesseract the output is one block of text. On 23 November, The Hollow Men sat on the right half of a 1920×1080 copy.

| What was measured | Value |
| --- | --- |
| Frame | 1920×1080 |
| Ink of `We are the hollow men` | 152×11 at (1083, 665), and the same line 152×11 at (1083, 747) |
| Gaps between those words | 4 to 6 pixels |
| The browser's element box for that line | 168×19 |
| `--psm 6` on the frame | one cell, `Welarelthelballow/men;` or `Weareihestiiedinen`, confidence 0, 3.6 s |
| `--psm 6 --dpi 300` on the frame | the same glued cell, 5.2 s |
| `--psm 3` on the frame | `We` `are` `the` `hollow` `men`, confidence about 87, 2.7 s. The engine estimated resolution 119 |
| `--psm 6` on a 280×120 crop of the verse | the five words, confidence about 90, 0.4 s |

The line is ordinary body text. The element is 19 pixels tall and the ink the reader saw is 11. The gaps are a few pixels. That size is readable, and the same command on a crop of only those lines split it. On the full frame, block mode glued it into one token. Page mode split it. Forcing `--dpi 300` did not unglue it and cost another second and a half.

The bound is the line against the frame, not a smaller font than the desktop uses. A peer that scales a 1920-wide frame down to the sidecar's 1024 long side turns an 11 pixel line into about 6 pixels and a 4 pixel gap into about 2. That is under the glue we measured. The peer reads the capture at the capture's size.

A level-5 cell longer than 40 characters is dropped. The glued verse was under that cap, so the drop did not remove it. The locate fallback can still hold a phrase inside one cell, and the bar is then the whole cell. The peer's job is to hand back the five words, so the first walk hits and the bar is their union.

Busy frames in the later tours posted a few hundred words, and the heaviest samples were around 700. That is the usual count: the output, chrome included, not a single window crop.

## The reply, shared

Whichever computer runs, the screen-text thread dials a separate process. One request is one frame: the width, the height, and the pixels the thread already copied. One reply is the columns for that width and height, confidence on the 0–100 scale, the 40-character cap, empty text dropped, a non-positive box dropped. The columns are equal length. Coordinates are capture pixels.

A newer frame replaces one the peer has not answered. The present loop does not wait. An absent peer, or a reply that fails the column check, logs once and the thread reads with Tesseract for the rest of the process. The peer does not open `presence.sock`, does not spawn a presence, does not own the layer shell, and does not take the sidecar's one completion slot.

## Two computers

**Tesseract in its own process.** The same `--psm 3` pass, the same 2.7 s, a core still busy for that long. The daemon's screen-text thread only waits on the socket, and a wedged recognizer is a process the daemon can leave behind. That is a real advantage for the body: the present loop, the tour, and speech keep running while the recognizer is stuck. The machine's CPU bill is the bill it has today. This is the CPU peer. It is not a model, and it has no kernel.

**A GPU kernel.** A spotter or a detector whose dispatch scores the frame on the GPU and returns boxes. G3's TensorRT shim is that computer inside the daemon. G6 moves the shim into a peer after a CUDA death. DeepStream is the same computer with a graph around it. The daemon core leaves the recognizer because the arithmetic moved. On this desktop the device is the Iris Xe, which also submits the disc, so the peer is acceptable when the present loop's frame time stays the time measured with the reader idle. That pair is the row G3 already records for TensorRT. The weights are unnamed. A chat completion is not this computer: it does not emit a box per word.

The socket's filename is unnamed either way. G6 still waits on the weights and that filename before the GPU peer has a commit title. The CPU peer can be titled without weights, because its recognizer is the one already measured.

## The compute budget

The measured machine is the budget.

| Bound | Figure |
| --- | --- |
| Frame the budget is for | 1920×1080, about 6 MB of RGB |
| Words on a usual output | a few hundred, up to about 700 when the desktop is busy |
| Line the reply must split | 11 pixels tall, gaps of 4 to 6 pixels, five words back |
| Page-mode cost of that frame | 2.7 s on one core, and the core stays busy because the next pass starts at once |
| Age of a posted reading | 8 s, then it is not offered |
| Crop that already splits the line | 280×120 in 0.4 s, which shows the ink is legible once it is large in its image |

A pass slower than the 2.7 s page mode is a staler glass than the reader we have. A pass past the 8 s age is a reading that expires as it is posted. Both computers live inside that band.

The CPU peer spends the 2.7 s on a core, outside the daemon. The GPU peer is the one whose pass can come in near one second and leave that core idle, and only while the Iris Xe still presents at the idle-reader time. The sidecar plan keeps `llama-server` at `-ngl 0` so a chat completion does not sit on that device. The kernel is a different resident. Until the present-time pair is filled, both peers stay opt-in and Tesseract inside the daemon is the process that starts.

A 2560×1440 output is about 1.8 times the pixels of this frame. The same rules apply, and the budget scales with the pixels. The long side of the image the model sees stays the capture's long side.

## Out of scope

| Left where it is | What |
| --- | --- |
| Tesseract inside the daemon | The default. `--psm 3`, no `--dpi`, `MIN_GAP` 100 ms, `MAX_AGE` 8 s. |
| The sidecar | Drafts, the judge, `llama-server`, the 1024 crop. |
| G3 | The in-process TensorRT shim, and the death that promotes it. |
| The weights and the socket filename | Still the gate on G6's commit title. |
| A rescale that shrinks the frame | The 11 pixel line is the bar. |
| Cutting a glued cell into letters | Locate already has that fallback. The peer's reply is words. |

## Done when this note is done

A later request names the weights and the socket, and the first acceptance is the Hollow Men line: 11 pixels tall, gaps of 4 to 6, on a 1920×1080 frame, returned as five words, in under 2.7 s, with Tesseract still the reader when the peer is absent.
