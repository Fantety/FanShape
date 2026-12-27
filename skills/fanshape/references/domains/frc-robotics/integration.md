# Whole-robot layout and FanShape acceptance

Use motion relationships and functional envelopes, not a schematic presented as a buildable assembly. Use mm (inches × 25.4), degrees and right-handed Z-up. Keep path coordinates, local joint frames and robot world coordinates distinct. Sources: [layout guidance, 2D and case studies](cases.md).

## One layout across subsystems

- Establish floor, forward and center plane, actual bumper, separate rule datum, field target, mounts and steering sweeps. Reserve battery exchange, shutdown, routing and service zones independently.
- Trace transfer openings back to frame reactions. Dropped or open frames can cost ground clearance, torsional paths or wiring space. Show impact bypass around cutouts. Reassess stiffness without removable superstructure; geometry alone cannot prove it.
- Start an extension from loaded low, high and far poses, then check stowage, overlap and offset support. For continuous routing map one drive path and transitions. For cascade label the stage driving the next one. List anchors, moving ends, redirects and changing lengths. Derive relative displacements instead of multiplying by stage count or summing world positions. Check both directions, slack, loss of power, cable returns and racking.
- Propagate pose through mount → elevator → arm → wrist → end effector. Maximum reach, gravity moment, minimum gap and cable pinch may occur at different poses. Include crossing, takeover, stage transition and reversal. For ordered motion specify prerequisites, feedback and recovery from interruption.

| Intent | Express or inspect in FanShape | Does not establish |
|---|---|---|
| Common handoff frame | Independent `param`, derived `let`, named local `datum` and instance `world_frame` | Surface fit from matching nominal coordinates |
| Relative motion | Separate repeated `instance` names, `ground` fixed group, `revolute` or `prismatic` with physical limits | Reliable connection from `place` or coaxiality |
| Joint axes | Local `fa` and `fb`, Z for axis, X for angular zero. Inspect coordinates, targets, limits and remaining freedom with `assembly`. | That fully locked is correct or every passive spin is wrong |
| Coupled motion | Derive coordinates from one input with signs, frames and domain stated. Drive one independent four-bar coordinate and solve the selected branch. | Automatic ratio, slip or load inference, or nonlinear coupling from two linear interpolations |
| Travel and clearance | `motion` on specified joint-driven pairs, `reach` for prescribed rigid travel; `compare` or `acceptance` at critical poses | Continuous safety, a positive gap or strength from nonpenetrating samples |
| Robustness | `trial` across candidate inputs; compare moving and protected datums. Save separately and recheck. | That a trial, sample or criterion persists in the source |

Check the installed `spec`, [assembly guide](../../core/modeling.md) and [relationship verification](../../core/quality.md). If studying both spin and swing, retain both freedoms. A simplified rigid stowage envelope must identify omitted internal motions.

## Example: slapdown intake → fixed transfer → adjustable shooter

This is a composite review, not a specific team. Ground the frame. Separate arm, arm roller, transfer and launch groups. Fixed transfer means **centers** fixed to the frame, not stationary surfaces. Never move its inlet with arm angle to hide a failed handoff.

| State | Change | Protect or recheck |
|---|---|---|
| Empty deploy/retract | Roller center follows arm arc | Frame and transfer fixed; clear bumper, modules and wires mid-stroke. Contact only the intended stops. |
| Working angle, piece extremes | Contact and squeeze | Receiver takeover, rigid core passage, offset entry and reversal |
| Park arm, turn through-shaft | Roller spins relative to arm | Deployment must not be driven. Report unmodeled phase as unverified. |
| Stage while aiming | Exit direction and moving inlet | Prevent early high-speed contact. Establish feed-angle window or return to load. |
| Aim during retraction | Both groups change | Check arm against shooter and piece against moving edges. Include either group leading and pauses, not just synchronized interpolation. |

**Numerical screen, not season data:** thickness 48–52 mm and free gap 49–51 mm give `48 - 51 = -3 mm` at the loose limit (no guaranteed grip) and `52 - 49 = 3 mm` demanded deformation at the tight limit (allowability unknown). Nominal zero hides both. Try floating compensation, longer upstream control or attitude limits, not just a narrower gap. See the [executable gap study](gap-study.md).

Record file, state or interval, instance pair, criterion, value and result. Separate required contact, clearance and compliant zones. Common rigid volume is penetration. Report planned squeeze explicitly; never excuse adjacent hard structure. Do not compare different time copies as coexisting objects. Even with empty `first_issue`, read pair distances, failures and unchecked frames; refine near critical regions. Missing evidence is unverified, a measured contradiction a violation.

Rebuild the requested delivery pose. Friction, impact deformation, lost motion, timing, cable fatigue, acquisition and scoring distributions need separate calculations or prototypes. Do not invent measurements for a concept. Follow [delivery](../../core/delivery.md) for editable source and evidence.
