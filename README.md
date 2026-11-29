# Wisp Shader Creator

Native Rust visual shader and timeline editor.

Drag a program tile onto another command to reorder it; moves that would make
the program invalid are kept as a source draft with an error instead of
replacing the last valid preview. A burgundy bar marks the insertion target.
Select a tile and press **Alt+Up/Down** to move it or **Delete** to remove it;
the shortcuts are ignored while the source editor has keyboard focus. Use
**Frame drawing** in the viewport to fit the complete project path and center
it in the camera. **Save** and **Load** preserve the camera angle, zoom, target,
and pan together with the project.

## Run

```powershell
cargo run
```

## Late Spark beginner walkthrough

1. Start with an empty project source.
2. Add `LAYER` from the Layers palette and enter `ink`: source gains `LAYER ink`.
3. Add `GOTO 0 0 8`: source gains `GOTO 0 0 8`; at 0.00 s the Wisp starts above the origin.
4. Add `POINT` and set name `origin`, material `cyan`: source gains `POINT origin MATERIAL cyan`; at 0.00 s a cyan rimmed point is visible.
5. Add `BEGIN_STROKE` with name `ribbon`, material `cyan`: it creates the ribbon.
6. Add `DOWN`, distance `10`, duration `2.0`: source gains `DOWN 10 OVER 2`; at 0.25 s the ribbon is 1.25 units long and the Wisp is at Z 6.75.
7. Add `END_STROKE`.
8. Add `OFFSET` with `-1.5`, target `POINT origin`, material `pink`: source gains `OFFSET -1.5 SET POINT origin MATERIAL pink`; the resolved time is 0.50 s and the point changes while the Wisp continues.
9. Add `AT` at `1.5`, target `STROKE ribbon`, material `pulse`: at 1.50 s the ribbon switches to the traveling pulse material.
10. Add `WAIT` for `3`: the scene ends at 5.00 s.

## Reversing Neon Helix light

Open Neon Helix, expand Material rules, select `pulse`, and change `time * 0.4` to `time * -0.4`. The same pulse rule will travel in the opposite direction along the helix without changing its geometry.
