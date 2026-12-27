# Authoring FanShape design domains

The [skill entry](../skills/fanshape/SKILL.md) routes a task; it is not a mechanical handbook. These are instructions for maintainers, not an extra runtime dependency. The complete `skills/fanshape/` directory is the unit of installation. Content is English, self-contained and usable offline. See also the [FRCDesign](FRCDesign.md) and [enclosure](EnclosureDesign.md) source maps.

## Choose one owner for each decision

| Layer | Owns | Does not own |
|---|---|---|
| [Core](../skills/fanshape/references/core/modeling.md) | Running the local program, files, syntax discovery, reconstruction, inspection and delivery | Product selection or process defaults |
| [Engineering](../skills/fanshape/references/engineering/index.md) | Transferable physical principles, methods, process limits and evidence | Product-specific sequences, season rules or vendor dimensions |
| [Domains](../skills/fanshape/references/domains/index.md) | When a pattern applies, the interfaces at risk, tradeoffs and acceptance for a product family | A copy of the language registry or universal numerical requirements |

Example: the definition of diametral clearance belongs in engineering. A roller throat and a connector opening both use clearance, but they have different failure criteria. One needs controlled contact over a range of pieces, the other needs room through the entire mating path. Keep those decisions separate. When two specialties overlap, assign one owner per shared frame and explicitly check the interface between them.

## Add a sibling domain

1. Start from a real decision that the existing topics cannot resolve. If only the process changed, extend `engineering/manufacturing/` instead. If only an operation changed, update core and its command tests.
2. Create `skills/fanshape/references/domains/<slug>/index.md` using lowercase kebab case. Register a direct relative Markdown link in the domain catalog. Include functional cues, common user vocabulary and a negative boundary. Update the skill description when the new work would otherwise be hard to discover. Do not require a new executable, router, account, library or all-domain reading pass.
3. Organize pages by the decision at hand. Give the minimum inputs, at least two viable options where a choice matters, the reason to switch, a failure that nominal geometry misses and evidence that distinguishes the options. Avoid a page for every heading if multiple decisions share the same geometry and test.
4. Link shared methods where needed. Keep examples illustrative, name assumptions, state units and conventions, distinguish physical requirements from estimates, and label unchecked cases. Identify the model revision, season or source of nontransferable values. Keep external source URLs and authorship notes in a separate `docs/` index, never as runtime prerequisites. Keep diagrams local with English titles, descriptions and labels.
5. Put small editable interface studies in `skills/fanshape/assets/studies/`, separate from the manufacturing gallery. Link each from its worked example. Use independent parameters for actual variations, not a gauge that automatically resizes its own opening. Use only supported operations and queries. A check should be able to fail for a physically meaningful reason.
6. Keep the products independent. The portable executable and MCP use their own help and sessions; they do not load the skill or these documents. Changes to actual modeling semantics require separate engine, language, documentation and both-interface tests. Adding advice alone does not add a CLI command, a protocol topic or a physical solver.

## Copyable domain index template

```markdown
# <Product family> design and review

Use when <functional cues and synonyms>. Do not infer <unsupported assumptions>.
For a concept, return <decision, tradeoff, next test>. For an edit, limit the
review to <affected interfaces, protected datums and states>.

Start from <controlling interface>. Establish <inputs, source, uncertainty>.
If <blocking conflict>, ask for <specific fact>; otherwise <reversible assumption>.

| Decision or symptom | Guide | Output for the next decision |
|---|---|---|
| <trigger> | [<decision>](<topic>.md) | <frame, bound or test> |

For a combined product, <owner> sets <datum or limit>. Recheck <shared state>.
At handoff report <critical results, failures, limits and next evidence>.
```

## Copyable decision page template

```markdown
# <Decision, not a component catalog>

Given <datum, state, source and limits>, choose <pattern> when <condition>.
Switch to <alternative> if <specific rejection test>.

1. Establish <independent parameters and derived relationship>.
2. Trace <load, working path or access sequence> through <critical states>.
3. Test <failure case> and <intentionally unchanged relationship> after a change.

| Requirement | Pair, region and state | Evidence and threshold | Still unverified |
|---|---|---|---|
| <intent> | <targets> | <measurement or observation> | <physical or supplier test> |

Worked counterexample: <nominal pass, adverse case and what changes the choice>.
```

## Acceptance before publishing

- Run `pwsh -NoProfile -File tests/skill.ps1` for source closure, registered domains and reachability. A circular set of valid links without a route from the entry is a failure. The package template recursively includes Markdown, SVG and ForgeScript under the skill resource directories. Keep the source archive inventory current when adding formats or maintainer docs.
- Add a direct replay in the skill branch of `tests/verify.ps1` for a new executable study. Parse only the intended query; do not execute arbitrary Markdown. Check the physical measurement and a negative outcome, not just an exit code. Existing examples: [connector](../skills/fanshape/references/domains/enclosures/port-study.md) and [roller gap](../skills/fanshape/references/domains/frc-robotics/gap-study.md).
- Run `pwsh -NoProfile -File scripts/package.ps1 -CheckOnly` with the native SDK available. This runs workspace tests, builds offline, extracts and validates both products separately, and checks the source archive without replacing published artifacts.
- Review decisions with realistic requests. The table below is a behavioral rubric, not a claim that a link checker evaluates an agent's reasoning.

| Request | Expected behavior | Reject |
|---|---|---|
| Resize the mounting plate and export STEP | Core edits, guard original and verify readback | Loading a robot or housing checklist solely because of mounting holes |
| Review a handheld sensor from a photo, no CAD yet | Reconstruction evidence plus grip, sensing field and service assumptions | Invented hidden electronics or unsolicited output files |
| Change a printed card carrier to molding | Preserve board datum, check narrowest drafted section, pull and parting | Adding draft to the old part and accepting the mouth width |
| Diagnose a robot handoff that fails during retraction | Moving-frame transfer and roller speed, receiver timing, test at fixed angles | Treating shared axes as rigid coupling or promising traction from CAD |
| Place a wired controller on a moving robot arm | One shared mount, motion, routing, enclosure access and service pose | Two independent static-fit approvals |
| Review an unfamiliar fixture | Shared joints, variation and assembly where relevant | Importing competition constraints or assuming a printing process |
