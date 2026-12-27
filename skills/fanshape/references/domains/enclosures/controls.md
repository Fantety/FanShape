# Controls: transmit the action, limit the load

Choose direct exposure only when the switch height, axis and protection suit it. Bridge a gap with a captive plunger, an offset with a lever, or consider a flexure, membrane or panel-mounted control. Account for installation, retention, reset and replacement, not just the opening.

## Button section and travel budget

Trace `finger → cap → guide → retaining shoulder → stem → rest gap → switch → board support`. Locate the stem on the switch axis. Check guide length, running clearance, cocking under an edge press, insertion side, cap capture, independent stop and return force. A short wide cap can bind even when centered.

For a direct, rigid, one-to-one actuator define `g` as the gap after closure, `s` as cap travel to the housing stop, `a` as required switch travel and `m` as maximum permitted total switch travel. Use the part drawing and [stack limits](../../engineering/tolerances.md):

- At rest require the intended gap; `g_min < 0` indicates preload unless deliberately specified.
- At the short stroke, `s_min - g_max >= a_max` plus any required reserve. At the long stroke, `s_max - g_min <= m_min`. If these bounds conflict, change the stack or actuator instead of assuming switch compliance.
- Include lost motion, lever ratio, seal compression and support deflection when applicable. Let a structural stop carry excessive press load. Check release after closing, not only trigger. Force, feel and fatigue require a sample.

For linked or powered controls, trace [motion, support and feedback](../../engineering/motion.md). For knobs check shaft reach, panel retention, finger radius and full sweep; for toggles and sliders follow hand and mechanism together through detents and endpoints. Test adjacent actuation, glove reach, accidental presses, recesses and tactile differentiation in the [normal grip](product-form.md).
