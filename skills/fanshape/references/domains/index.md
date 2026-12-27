# Select design guidance by function

Use the requested outcome to set scope. A photo, imported part, manufacturing process or preferred tool describes **how** to work, not the whole product. Identify what must be supported, moved, connected, protected or reached. Select all matching rows, then only the relevant topics in each guide.

| Evidence in the task, even without a domain name | Start here | Limit the scope |
|---|---|---|
| FIRST Robotics Competition, robot game-piece handling, scoring, field constraints, pit service or robot subsystem review | [FRC robotics](frc-robotics/index.md) | For a non-competition drive, arm or lift, borrow the relevant mechanical pattern only. Do not import game rules. |
| Housing, case, cover, instrument, handheld product, embedded module, battery bay, panel or guard with protected components, openings or service access | [Electronic and electromechanical enclosures](enclosures/index.md) | Apply to subassemblies too. A hollow shape alone does not imply electronics, a lid or a particular process. |
| Neither, or only a shared interface, fit, joint, fabrication or access question | [Shared engineering decisions](../engineering/index.md) | Use [core modeling](../core/modeling.md) directly for a specified simple shape. Never force a product analogy. |

**Combine by interface, not by concatenating checklists.** For a controller on a moving robot, the robot owns the mount frame, vibration exposure, travel, forbidden zones and service pose; the housing owns the board, retention, shell and plug access. Share one connector datum and harness route. Check lid/tool access at the service pose and cable clearance through robot travel. Evaluate the selected process once. If the lid only clears after removing a frame member, change the split or agree on the service operation rather than marking both subsystems complete.

Keep explicit requirements and verified mating data above examples. Surface conflicts between hard constraints; ask only for decisions that change feasibility, architecture or acceptance. For edits, reopen the affected topics plus adjoining interfaces. Finish with [evidence for each critical relationship](../core/quality.md), not a list of documents read.
