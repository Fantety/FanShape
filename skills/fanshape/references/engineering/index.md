# Engineering decisions across products

Start with the controlling interface. If the outside is constrained, reserve its boundary and installation path first; otherwise work from functional surfaces and the volumes required to use them. Keep a short record for consequential decisions:

`requirement → source and uncertainty → datum and state → design response → test and limit → result or open risk`

Separate fixed limits, required functions, process capabilities and appearance preferences. Record whether each input is measured (including method), specified (revision and variant), inferred or assumed. If sources disagree, do not average them. Keep unknowns adjustable, test plausible bounds and state what would change the choice. Compare alternatives against the same failure condition.

| Question | Read | Expected decision |
|---|---|---|
| Can it be inserted, operated, connected, removed and serviced? | [State and envelope planning](assembly.md) | Order, paths, keep-outs and moving groups |
| Which members move together, who drives them, and what reacts the load? | [Motion and feedback](motion.md) | Parent frames, freedoms, drive ratios, limits and output error |
| Will it fit, engage and stay aligned across variation? | [Tolerance chains](tolerances.md) | Worst loose and tight conditions, with independent inputs |
| What locates, supports, clamps or stops it? | [Joints and fasteners](fasteners.md) | Reaction path, hardware stack and tool access |
| Can this particular process produce it? | [Manufacturing selection](manufacturing/index.md) | Build direction, process-specific features and validation |
| How should a change propagate? | [Core modeling](../core/modeling.md), [editing](../core/editing.md) and [acceptance](../core/quality.md) | Derived features, fixed references, perturbed cases and evidence |

For a new design, establish envelopes and interfaces before committing to stock, splits or details. For a review, prioritize the first failed relationship and its consequences. For a redesign, preserve unrelated geometry. Keep a failed option only when it explains a tradeoff. A physical prediction needs evidence beyond nominal solid geometry.
