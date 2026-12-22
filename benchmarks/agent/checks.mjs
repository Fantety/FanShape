// Independent analytic acceptance criteria. No grading by source substrings,
// topology numbers, diagnostic wording or the participant's success claim.
const near = (a, b, tol = 1e-3) => Number.isFinite(a) && Math.abs(a - b) <= tol;
const vec = (v, ref, tol) => Array.isArray(v) && v.length === ref.length && ref.every((x, i) => near(v[i], x, tol));
const X = [1,0,0], Y = [0,1,0], Z = [0,0,1];
function pose(frame, origin, u = X, normal = Z) {
  return vec(frame?.origin, origin) && vec(frame.u, u, 1e-6) && vec(frame.normal, normal, 1e-6);
}
// Independent Rodrigues rotation of the guide direction and the carried point.
function rotate([x,y,z]) {
  const a = 41 * Math.PI / 180, c = Math.cos(a), s = Math.sin(a) / Math.sqrt(14);
  const d = (x + 2*y + 3*z) * (1-c) / 14;
  return [x*c+(2*z-3*y)*s+d, y*c+(3*x-z)*s+2*d, z*c+(y-2*x)*s+3*d];
}
export function readChecks(id, answer) {
  const a = answer ?? {};
  switch (id) {
    case 'sketch-space': return { 'space.definition': vec(a.definition, [3,1,1]), 'space.world': vec(a.world, [101,21,7]) };
    case 'solved-tip': case 'typed-tip': return {
      'space.solved': vec(a.point, rotate([1,2,8+14]).map((x,i) => x + [11,-4,6][i])),
      'space.direction': vec(a.normal, rotate(Z), 1e-6),
    };
    case 'twin-bores': return { count: a.count === 2, radius: near(a.radius,3), 'space.axis': vec(a.point, [30,20,-3]) };
    default: throw Error(`Unknown read task: ${id}`);
  }
}

// Read-only probes use an isolated verifier, never the measured MCP session.
export async function buildChecks(task, params, inspect) {
  const summary = await inspect();
  const checks = {
    parameters: Object.entries(params).every(([k,v]) => near(summary.params?.[k],v,1e-9)),
  };
  const parts = summary.parts ?? {};
  const solid = (name, volume, size) => {
    const p = parts[name];
    return p?.solids === 1 && near(p.volume, volume, volume * 1e-6) && vec(p.size, size);
  };
  if (task.id === 'persistent-bore') {
    const { pitch, bore, thickness: h } = params;
    const { top_face: top, seat } = (await inspect({kind:'datums'})).entries ?? {};
    const bound = (d,op) => d?.operation === op && d.space === 'part' && d.owner === 'plate' &&
      d.binding?.count === 1 && d.binding.basis === 'explicit_u';
    const holes = (await inspect({kind:'faces',type:'cylinder'})).faces ?? [];
    return { ...checks,
      plate: Object.keys(parts).length === 1 && solid('plate', (60*40 - 2*Math.PI*(bore/2)**2)*h, [60,40,h]),
      pair: holes.length === 2 && [-pitch,pitch].every(x => holes.some(f => near(f.radius,bore/2) && vec(f.centroid,[x,0,0]))),
      rules: bound(top,'datum_plane') && bound(seat,'datum_axis'),
      'space.plane': pose(top?.frame,[0,0,h/2]),
      'space.bore': vec(seat?.frame?.origin?.slice(0,2), [pitch,0]) && vec(seat.frame.normal,Z,1e-6) && vec(seat.frame.u,X,1e-6),
    };
  }
  const assembly = await inspect({kind:'assembly'});
  const instances = assembly.instances ?? {};
  checks.fixed = assembly.dof === 0 && assembly.drift_dof === 0;
  if (task.id === 'clocked-pin') {
    const { h, reach } = params;
    return { ...checks,
      pin: Object.keys(parts).length === 1 && solid('mounted', 4*Math.PI*h, [h,4,4]) &&
        instances.mounted?.definition === 'pin' && instances.mounted.grounded === true,
      'space.clock': pose(instances.mounted?.pose,[30-h,20+reach,10],Y,X),
      'space.center': vec(parts.mounted?.centroid,[30-h/2,20+reach,10]),
    };
  }
  const guide = assembly.mates?.guide;
  const [a,b] = task.id === 'joint-alias' ? ['base','slide'] : ['a','b'];
  checks.drive = Object.keys(parts).length === 2 && instances[a]?.grounded === true && instances[b]?.grounded === false &&
    guide?.kind === 'prismatic' && guide.a === a && guide.b === b &&
    near(guide.joint?.coordinates?.travel?.target, params.stroke ?? params.travel);
  if (task.id === 'joint-alias') {
    return { ...checks,
      parts: solid(a,1600,[8,50,4]) && solid(b,192,[6,8,4]) && instances[a]?.definition === 'rail' && instances[b]?.definition === 'pad',
      'space.base': pose(instances[a]?.pose,[40,10,5],Y),
      'space.slide': pose(instances[b]?.pose,[40,22,9+params.stroke],Y) && vec(parts[b]?.centroid,[40,22,9+params.stroke]),
    };
  }
  if (task.id !== 'seat-owner') throw Error(`Unknown model task: ${task.id}`);
  const entries = (await inspect({kind:'datums',instance:'b'})).entries ?? {};
  const seat = entries.seat;
  return { ...checks,
    rods: [a,b].every(name => solid(name,32*Math.PI,[4,4,8]) && instances[name]?.definition === 'rod'),
    alias: seat?.alias_of === 'end' && seat.consumed_by.some(e => e.to === 'guide' && e.path === 'prismatic.fb'),
    'space.owner': seat?.space === 'instance' && seat.owner === 'b' && pose(seat.frame,[0,0,4]),
    'space.solved': pose(instances.a?.pose,[10,0,2]) && pose(instances.b?.pose,[10,0,params.travel-2]) &&
      pose(seat?.world_frame,[10,0,params.travel+2]),
  };
}
