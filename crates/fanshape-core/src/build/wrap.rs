//! Convex external tangents with an explicit contact order. A disk represents
//! design intent: never discard one just because it is inside the envelope.
use super::*;
use crate::sketch::Boundaries;
use k::TOL;
use std::f64::consts::TAU;

#[derive(Clone, Copy)]
struct Disk {
    x: f64,
    y: f64,
    r: f64,
}
type Normal = [f64; 2];

impl Disk {
    fn point(self, [nx, ny]: Normal, extra: f64) -> Point3 {
        [
            self.x + nx * (self.r + extra),
            self.y + ny * (self.r + extra),
            0.,
        ]
    }
}

// Outward (right-hand) normal of each directed tangent. At the two
// contacts n.(b-a) = ra-rb. Work in relative coordinates even far from O.
fn normals(disks: &[Disk]) -> Result<Vec<Normal>> {
    let n = disks.len();
    let mut normals = Vec::with_capacity(n);
    for i in 0..n {
        let j = (i + 1) % n;
        let (a, b) = (disks[i], disks[j]);
        let (dx, dy) = (b.x - a.x, b.y - a.y);
        let d = dx.hypot(dy);
        let dr = a.r - b.r;
        if d - dr.abs() <= TOL.length {
            return Err(invalid(format!(
                "wrap disks {} and {} have no distinct outer tangent",
                i + 1,
                j + 1
            )));
        }
        let u = dr / d;
        let v = ((1. - u) * (1. + u)).sqrt();
        let nx = u * (dx / d) + v * (dy / d);
        let ny = u * (dy / d) - v * (dx / d);
        for (k, c) in disks.iter().enumerate() {
            if k != i && k != j && nx * (c.x - a.x) + ny * (c.y - a.y) + (c.r - a.r) >= -TOL.length
            {
                return Err(invalid(format!(
                    "wrap needs convex perimeter order with an exposed arc on every disk; check disks {}, {}, {} for hidden or crossed contacts",
                    i + 1,
                    j + 1,
                    k + 1
                )));
            }
        }
        normals.push([nx, ny]);
    }
    Ok(normals)
}

fn contour(disks: &[Disk], normals: &[Normal], extra: f64) -> Result<Op> {
    let mut edges = Vec::with_capacity(disks.len() * 2);
    let start = disks[0].point(normals[0], extra);
    let mut turn = 0.;
    for (i, &[x, y]) in normals.iter().enumerate() {
        let j = (i + 1) % disks.len();
        let [u, v] = normals[j];
        let arc = (x * v - y * u).atan2(x * u + y * v).rem_euclid(TAU);
        turn += arc;
        // A major arc on a large end is expected. Never use the short-arc
        // bisector or approximate the perimeter by a sampled polygon.
        let (s, c) = (arc * 0.5).sin_cos();
        let disk = disks[j];
        let r = disk.r + extra;
        if r * (1. - c) <= TOL.length || 2. * r * s <= TOL.length {
            return Err(invalid(
                "wrap contact arc below tolerance; move the disks or adjust their radii",
            ));
        }
        edges.push(Segment::Line(disk.point([x, y], extra)));
        edges.push(Segment::CircularArc {
            center: [disk.x, disk.y],
            radius: r,
            start: y.atan2(x),
            sweep: arc,
        });
    }
    if (turn - TAU).abs() > TOL.direction {
        return Err(invalid("wrap must make one convex turn"));
    }
    Ok(Op::Profile(start, edges))
}

impl<K: Kernel> Builder<'_, K> {
    pub(super) fn wrap(&self, call: &Call) -> Result<Boundaries<K::Shape>> {
        let rows = call.arg("disks")?.list()?;
        if !(2..=64).contains(&rows.len()) {
            return Err(invalid("wrap requires 2..64 disks in perimeter order"));
        }
        self.charge(rows.len() * rows.len())?;
        let offset = call.default_num("offset", 0.)?;
        let wall = call.args.get("wall").map(Value::num).transpose()?;
        if wall.is_some_and(|w| w <= TOL.length) {
            return Err(invalid(
                "wrap wall must exceed the length tolerance; omit wall for a filled profile",
            ));
        }
        let mut disks = Vec::with_capacity(rows.len());
        for (i, row) in rows.iter().enumerate() {
            let [x, y, r] = row.list()? else {
                return Err(invalid("wrap expects (x,y,radius) triples"));
            };
            let (x, y, r) = (x.num()?, y.num()?, r.num()?);
            let outer = (r + offset) + wall.unwrap_or(0.);
            if r <= TOL.length
                || r > 1e9
                || r + offset <= TOL.length
                || x.abs().max(y.abs()) + outer > 1e9
            {
                return Err(invalid(format!(
                    "wrap disk {} requires positive original and offset radii above tolerance and a profile within +/-1e9 mm",
                    i + 1
                )));
            }
            disks.push(Disk {
                x,
                y,
                r: r + offset,
            });
        }
        let normals = normals(&disks).or_else(|original| {
            // Preserve the starting disk across a winding reversal (lofts).
            disks[1..].reverse();
            normals(&disks).map_err(|_| original)
        })?;
        let face = |extra| self.op(contour(&disks, &normals, extra)?, &[], 0);
        let outer = face(wall.unwrap_or(0.))?;
        let holes = match wall {
            Some(_) => vec![(vec!["inner".into()], face(0.)?)],
            None => vec![],
        };
        Ok(Boundaries { outer, holes })
    }
}
