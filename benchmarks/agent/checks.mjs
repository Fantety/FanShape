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

// Read-only probes use an isolated verifier, never the participant’s saved design.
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
  if (task.category) return { ...checks, ...await designChecks(task.id, params, parts, solid, inspect) };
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

// A receipt proves only the identified pair and coordinates actually sampled.
// Accept reversed pairs, finer grids or several requests covering the same grid.
export function collectSamples(task, data, samples) {
  if (data.sampling !== 'discrete') return;
  const i = data.drives.findIndex(d => d.joint === task.joint && d.coordinate === task.coordinate);
  if (i < 0) return;
  for (const frame of data.frames) {
    const pair = frame.interference?.find(({a,b}) =>
      (a === task.moving && b === task.obstacle) || (b === task.moving && a === task.obstacle));
    if (!['penetrating','separated','contact'].includes(pair?.state)) continue;
    const index = Math.round(frame.values[i] / task.step);
    if (index >= 0 && index < task.steps && near(frame.values[i],index*task.step,1e-6)) samples.add(index);
  }
}

export function motionChecks(task, answer, samples) {
  return {
    coverage: samples.size === task.steps,
    first: near(answer?.first,task.first), count: answer?.count === task.count,
    scope: answer?.scope === 'samples',
  };
}

// Check independent material, placement and interface invariants. A correct
// parameter list alone or a geometry with just the right bounding box fails.
async function designChecks(id, p, parts, solid, inspect) {
  const pi = Math.PI, origin = [0,0,0];
  const only = (...names) => Object.keys(parts).length === names.length && names.every(n => Object.hasOwn(parts,n));
  const centered = (name,volume,size,center = origin) => solid(name,volume,size) && vec(parts[name].centroid,center);
  const faces = async part => (await inspect({kind:'faces'},part)).faces ?? [];
  const plane = (fs,center,axis,area) => fs.some(f => f.kind === 'plane' && vec(f.centroid,center) &&
    vec(f.axis,axis,1e-6) && near(f.area,area,area*1e-6));
  // All bores in this group have complete circular walls parallel to Z.
  const cylinder = (fs,r,h,center = origin) => fs.some(f => f.kind === 'cylinder' && near(f.radius,r) &&
    near(Math.abs(f.axis[2]),1,1e-6) && vec(f.centroid,center) && near(f.area,2*pi*r*h,2*pi*r*h*1e-6));
  const separated = async (a,b,gap) => {
    const pair = await inspect({kind:'interference',a,b});
    return pair.state === 'separated' && near(pair.distance,gap);
  };
  switch (id) {
    case 'edit-shared': {
      const {instances = {}, dof} = await inspect({kind:'assembly'});
      const names = ['left','right'];
      const checks = {fixed:only(...names) && dof === 0};
      for (const [i,name] of names.entries()) {
        const center = [(i ? 1 : -1)*p.pitch/2,0,0], r = p.bore/2;
        checks[`space.${name}`] = instances[name]?.definition === 'pad' && instances[name].grounded &&
          pose(instances[name].pose,center) && centered(name,6*(320-pi*r*r),[20,16,6],center) &&
          cylinder(await faces(name),r,6,center);
      }
      return checks;
    }
    case 'edit-margins': case 'edge-margin': {
      const {width,margin} = p, x = width/2-margin;
      const fs = await faces('panel');
      return {
        panel: only('panel') && centered('panel',5*(width*34-18*pi),[width,34,5]),
        'space.margin': [-x,x].every(cx => cylinder(fs,3,5,[cx,0,0])),
      };
    }
    case 'constant-wall': {
      const {outer,wall} = p, inner = outer-wall, h = 2*wall;
      const fs = await faces('ring');
      return {
        ring: only('ring') && centered('ring',pi*(outer**2-inner**2)*h,[2*outer,2*outer,h]),
        walls: cylinder(fs,outer,h) && cylinder(fs,inner,h),
      };
    }
    case 'edit-sleeve': case 'radial-fit': {
      const r = p.diameter/2, bore = r+p.gap;
      const fs = await faces('sleeve');
      return {
        shaft: only('shaft','sleeve') && centered('shaft',pi*r*r*24,[2*r,2*r,24]) && cylinder(await faces('shaft'),r,24),
        sleeve: centered('sleeve',10*pi*(144-bore**2),[24,24,10]) && cylinder(fs,12,10) && cylinder(fs,bore,10),
        'space.clearance': await separated('shaft','sleeve',p.gap),
      };
    }
    case 'rectangular-fit': {
      const {width,gap} = p, w = width+2*gap, h = 8+2*gap;
      const fs = await faces('frame');
      return {
        key: only('key','frame') && centered('key',width*8*16,[width,8,16]),
        frame: centered('frame',(40*26-w*h)*6,[40,26,6]),
        window: [-1,1].every(s => plane(fs,[s*w/2,0,0],[-s,0,0],6*h) && plane(fs,[0,s*h/2,0],[0,-s,0],6*w)),
        'space.clearance': await separated('key','frame',gap),
      };
    }
    case 'opposed-jaws': case 'upright-stop': {
      const {instances = {},dof,drift_dof} = await inspect({kind:'assembly'});
      const jaws = id === 'opposed-jaws';
      const [a,b] = jaws ? ['left','right'] : ['base','upright'];
      const fixed = only(a,b) && dof === 0 && drift_dof === 0 && [a,b].every(n => instances[n]?.grounded);
      if (jaws) {
        const x = (p.opening+p.depth)/2;
        return {
          fixed, 'space.clearance': await separated(a,b,p.opening),
          'space.jaws': [a,b].every((name,i) => {
            const center = [i ? x : -x,0,0];
            return instances[name]?.definition === 'jaw' && pose(instances[name].pose,center) &&
              centered(name,p.depth*120,[p.depth,20,6],center);
          }),
        };
      }
      const center = [12,0,3+p.gap+p.length/2];
      return {
        fixed, 'space.clearance': await separated(a,b,p.gap),
        'space.base': pose(instances[a]?.pose,origin) && centered(a,40*24*6,[40,24,6]),
        'space.stop': pose(instances[b]?.pose,center,[0,0,-1],X) && centered(b,p.length*32,[4,8,p.length],center),
      };
    }
    case 'quarter-bend': {
      const {r,bend} = p, area = pi*r*r;
      const fs = await faces('rod');
      return {
        rod: only('rod') && solid('rod',area*pi*bend/2,[bend+r,bend+r,2*r]),
        arc: fs.some(f => f.kind === 'torus' && near(f.radius,bend) && near(Math.abs(f.axis[2]),1,1e-6)),
        'space.ends': plane(fs,origin,[-1,0,0],area) && plane(fs,[bend,bend,0],Y,area),
      };
    }
    case 'square-taper': {
      const {height,tip} = p;
      const fs = await faces('taper');
      const middle = await inspect({kind:'section',axis:'z',offset:height/2},'taper');
      return {
        taper: only('taper') && solid('taper',height*(24**2+24*tip+tip**2)/3,[24,24,height]),
        'space.ends': plane(fs,origin,[0,0,-1],24**2) && plane(fs,[0,0,height],Z,tip**2),
        section: middle.edges === 4 && near(middle.length,2*(24+tip)),
      };
    }
    case 'blind-floor': {
      const {thickness:h,floor_t:t} = p;
      const fs = await faces('block');
      return {
        block: only('block') && solid('block',600*h-16*pi*(h-t),[30,20,h]) && plane(fs,origin,[0,0,-1],600),
        'space.floor': plane(fs,[0,0,t],Z,16*pi) && cylinder(fs,4,h-t,[0,0,(h+t)/2]),
      };
    }
    case 'clocked-pattern': {
      const fs = await faces('wheel');
      return {
        wheel: only('wheel') && centered('wheel',pi*(35**2-6**2-6*2**2)*6,[70,70,6]) && cylinder(fs,35,6),
        hub: cylinder(fs,6,6),
        'space.pattern': [0,1,2,3,4,5].every(i => {
          const angle = (p.phase+i*60)*pi/180;
          return cylinder(fs,2,6,[p.pcd*Math.cos(angle)/2,p.pcd*Math.sin(angle)/2,0]);
        }),
      };
    }
    default: throw Error(`Unknown design task: ${id}`);
  }
}
