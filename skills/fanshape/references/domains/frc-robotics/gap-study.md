# Study: roller clearance is not reliable pickup

Copy [roller-gap.iforge](../../../assets/studies/roller-gap.iforge) into a writable project. These illustrative dimensions are not season data. Evaluate two parallel 40 mm rollers at nominal 90 mm center spacing with ±1 mm center error. Assume a required rigid passage of at least 49.5 mm. Separately ask whether a compliant 48–52 mm local piece section can always be gripped.

```sh
fanshape inspect roller-gap.iforge --query '{"kind":"trial","candidates":[{"id":"nominal","set":{"center_error":0}},{"id":"tight","set":{"center_error":-1}},{"id":"loose","set":{"center_error":1}}],"checks":[{"id":"throat","type":"clearance","a":"fixed_roller","b":"moving_roller","minimum":49.5}]}' --json
```

Expect measured free gaps 50 mm (pass), 49 mm (violation) and 51 mm (pass). These results concern **only the lower bound on rigid passage**. The loose setting passes that bound but leaves a 48 mm piece 3 mm short of contact across the throat. The tight setting asks a 52 mm piece to deform by 3 mm. A rigid-clearance pass cannot certify traction or acceptable squeeze.

Before narrowing the gap, compare compliance, earlier guidance or a longer upstream handoff. Recheck hard obstacles separately from deformable surfaces. Test loaded speed, wear and offset pickup on a prototype. See [intake design](intake.md) and [parameter trials](../../core/quality.md).
