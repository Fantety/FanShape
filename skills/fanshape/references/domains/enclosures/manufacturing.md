# Process choice and transfer for housings

Choose a direction for each shell, control, carrier and cover. Keep **product** inputs (envelope, host mount, board plane, connector centers, optical axes, grip, functional zones, main harness path) separate from **process** inputs (wall, boss, rib, joint profile, hole fit, compensation, draft, support and finish).

| Process | Evaluate on this housing |
|---|---|
| [FDM](../../engineering/manufacturing/fdm.md) | Compare an open-up tray with the cosmetic side on the bed. Check ledges, port roofs, first-layer interference on lips, boss perimeter paths, snap root orientation, seam flatness and support removal from ducts. |
| [Resin or powder](../../engineering/manufacturing/resin-and-powder.md) | Trace cleanup through channels, screw pockets and double skins. Plan how any drain or cleanout opening affects appearance and ingress. |
| [Molding](../../engineering/manufacturing/injection-molding.md) | Fix the fit section before drafting each guide. Check slide needs at ports and catches, cored bosses behind show surfaces, rib intersections, shutoffs, ejector marks and seal lands. |
| Other or unspecified | Use [process selection](../../engineering/manufacturing/index.md); leave unconfirmed capability and compensation explicit. |

**Prototype to molded production:** preserve validated interface coordinates, not printed feature geometry. Compare the original split with a seam through lateral openings. Replace thick printed supports with cored and ribbed structures as appropriate. Recalculate the narrowest rail width over its full depth, engagement at stops and remaining wall behind styling. Recheck board insertion, port registration, seams, tool access, release and appearance in both revisions. Record unresolved tooling decisions and request sample verification. A successful print is not a moldability test.
