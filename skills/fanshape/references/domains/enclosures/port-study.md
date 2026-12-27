# Study: a plug fits at nominal position but loses clearance

Copy [port-fit.iforge](../../../assets/studies/port-fit.iforge) into a writable project. This is a local section, not a complete product. A 16 × 8 mm plug gauge passes through an 18 × 12 mm opening along Y. Assume an illustrative minimum edge gap of 0.5 mm. The actual board can shift the plug in X independently of the fixed panel. Do not move both parts together to make the trial pass.

```sh
fanshape inspect port-fit.iforge --query '{"kind":"trial","candidates":[{"id":"centered","set":{"offset_x":0}},{"id":"shifted","set":{"offset_x":0.75}},{"id":"relieved","set":{"offset_x":0.75,"opening_width":19}}],"checks":[{"id":"edge","type":"clearance","a":"panel","b":"plug","minimum":0.5}]}' --json
```

Read the **candidate results**, not the exit status. Expected nearest gaps: centered 1 mm (pass), shifted 0.25 mm (violation despite no collision), relieved 0.75 mm (pass). The side bound is `(opening_width - plug_width)/2 - abs(offset_x)` while the vertical gap is 2 mm. Try the opposite offset and the largest plug independently. If the adjacent wall cannot spare the width, improve board location or revise the mate instead.

This checks the overmold section at one depth only. The gauge is not a manufacturing part. Recheck [full mating depth, grip and removal](connectors.md), adjacent webs and seal lands on the actual design. A [trial](../../core/quality.md) never updates the saved design.
