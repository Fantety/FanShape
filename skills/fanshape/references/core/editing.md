# File-based edits and recovery

Each command reads an explicit source. Keep the original and name each candidate separately. This works for a project in any directory; use absolute paths when the working directory changes. For relative external paths keep the declaring file in its original directory or use a verified bundle.

## Choose an edit

- Create a complete UTF-8 `.iforge` or pass a complete script via `eval --code 'part body=box(60,30,5)' --save body.iforge --json`. Use `--base-dir` for relative references in inline source.
- `--set width=100 --set depth=60` replaces entire `param` expressions with numbers. Use each parameter once and unique keys in JSON objects. Preserve derived values as `let`. Recheck a second value to test whether dependent geometry really follows.
- `--patch` takes one fragment against an existing file. It can add new `param`, `let`, `template` and `part` declarations, including forward references. Each existing local part may be extended once per batch, with multiple operations. Editing a shared definition affects all its instances. Once instances exist, new definitions are unplaced until instantiated in full source.
- Example fragment for the [plain plate](../../assets/examples/incremental-base.iforge), supplied as **one** argument:

```text
param bore=8
let lid_h=depth/10
extend plate | hole(d=bore,tag=center)
part lid=box(width,depth,lid_h) | move(0,0,20)
```

Do not combine a patch with parameter overrides, inline input, dependency updates, layout, cache or bundle creation. Use separate saved files. To change an existing feature, assembly or dependency declaration, edit a copy of the complete source. The saved file contains normal ForgeScript, never an edit log.

## Recover before continuing

Read `error.code`, `reason`, `suggestion`, `line`, `feature` and `argument` when present. Compare `edit.patch_line` with `edit.source_line`. Use `inspect SOURCE --query '{"kind":"source","name":"plate"}' --json` for one local declaration; follow `next_offset` with `offset` on the same unmodified file. Correct the failing fragment and apply it to the last good input, not a partial result. If the input itself fails to load, fix the original error in a separate copy first.

For ambiguous selections inspect `error.selection`, faces and edges before refining the selector. For a failed chamfer or fillet reduce its size or narrow its edge set. For Boolean failures check overlap and intended volume. Do not silently drop a requirement.

A failed export may still leave some files written. Check `exports` and `failures` individually. For directory errors also read `delivery_failures.cache` and `delivery_failures.bundle` (`path` and `error`); use fresh directories for retries. Reopen the **new** saved design and retry only missing outputs. If the new source was not saved, reconstruct from the original input and exact changes, then verify again. Never use the unmodified input to replace a missing edited export.
