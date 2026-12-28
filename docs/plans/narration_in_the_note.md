# The narration and the note

27 December 2026. Speculative. Not started. Raised beside the mouse plan and kept apart from it. [`mouse_on_the_glass.md`](mouse_on_the_glass.md) does not depend on this, and the notes field in that plan still opens on the stored note.

## The two strings

The tour speaks the narration. `Locus.narration` is the model's line for the citation, cut at `NARRATION_CAP` (300) in `daemon/src/protocol.rs`. The comment on the field says selection does not speak it and the tour item does. The task copies that string onto the item, and the item's narration is what a pass speaks.

The notes field shows a different string. `open_row_note` loads `ledger.latest_revision`. A typed edit is `commit_typed`, the `addNote` revision. The person writes it, on T1. T2 and T3 may read a note and may not write one. The tour does not read the revision when it speaks.

An edit in the field is silent on the next pass. The spoken line stays the one the model stored.

## What would make the edit heard

The wish is that a person's edit is what a later pass speaks. Two ways to get a look at that line were named.

The field can open on the narration when the phrase has no note yet. The draft starts as that line, and a saved edit is still a note. The tour keeps speaking the narration unless the edit is also written back onto the line the tour speaks. Seeding the field, by itself, leaves the replay on the model's line.

Or the narration and the note are one string. The field shows it. A committed edit replaces it. The next pass speaks the edit.

Hearing the edit on replay is the second way, or the first way with the edit copied onto the spoken line. This note does not pick which.

## Who may write the line

The model writes the narration when the locus is chosen. The person writes the note, and the model is not allowed to write a note. One string has to decide whether the person's edit replaces the model's line, and whether a later selection may write that line again. Those two writers are the knot. This note does not untie it.

## Out of scope

The click timing in the mouse plan. Speaking the draft while it is being typed. The replay is the pass that already speaks the narration. Raising the 300-character cut. A new MCP tool.
