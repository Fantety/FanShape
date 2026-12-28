//! Part 21 scheduling index. This is intentionally a *recognizer*, not a STEP
//! reader. A single DATA section, ordinary product links and disjoint geometry
//! representations are required. All transfer semantics stay with OCCT.
use super::*;
use std::collections::BTreeSet;

const KEY: &str = "p21-graph-v3";
const MAX_ROWS: usize = 4_000_000;
const MAX_REFS: usize = 12_000_000;
const COMMON: u32 = 1;
const STYLE: u32 = 2;
const SHAPE: u32 = 3;
const GEOM: u32 = 4;
const LINK: u32 = 5;
const SDR: u32 = 6;
const PDS: u32 = 7;
const PD: u32 = 8;
const USAGE: u32 = 9;
const MAPPED: u32 = 10;
const TOPO: u32 = 11;
const GEOMETRY: u32 = 12;
const SPLINE: u32 = 13;
const TRIM: u32 = 14;
const PARAM: u32 = 15;
const NET: u32 = 16;
const SHELL: u32 = 17;
const TRANSFORM: u32 = 18;
const PLACEMENT: u32 = 19;

// A closed list: an unfamiliar inverse relationship might change a transfer.
fn kind(s: &[u8]) -> Option<u32> {
    Some(match s {
        b"SHAPE_REPRESENTATION" => SHAPE,
        b"CONTEXT_DEPENDENT_SHAPE_REPRESENTATION" => PLACEMENT,
        b"ADVANCED_BREP_SHAPE_REPRESENTATION" | b"MANIFOLD_SURFACE_SHAPE_REPRESENTATION" => GEOM,
        b"SHAPE_REPRESENTATION_RELATIONSHIP" => LINK,
        b"SHAPE_DEFINITION_REPRESENTATION" => SDR,
        b"PRODUCT_DEFINITION_SHAPE" => PDS,
        b"PRODUCT_DEFINITION" => PD,
        b"NEXT_ASSEMBLY_USAGE_OCCURRENCE" => USAGE,
        b"MAPPED_ITEM" | b"REPRESENTATION_MAP" => MAPPED,
        b"PRODUCT"
        | b"PRODUCT_DEFINITION_FORMATION_WITH_SPECIFIED_SOURCE"
        | b"PRODUCT_DEFINITION_FORMATION"
        | b"PRODUCT_RELATED_PRODUCT_CATEGORY"
        | b"APPLICATION_CONTEXT"
        | b"APPLICATION_PROTOCOL_DEFINITION"
        | b"PRODUCT_CONTEXT"
        | b"PRODUCT_DEFINITION_CONTEXT"
        | b"ITEM_DEFINED_TRANSFORMATION"
        | b"PARAMETRIC_REPRESENTATION_CONTEXT"
        | b"DIMENSIONAL_EXPONENTS"
        | b"UNCERTAINTY_MEASURE_WITH_UNIT"
        | b"PLANE_ANGLE_MEASURE_WITH_UNIT"
        | b"LENGTH_MEASURE_WITH_UNIT"
        | b"REPRESENTATION_RELATIONSHIP"
        | b"REPRESENTATION_RELATIONSHIP_WITH_TRANSFORMATION"
        | b"GEOMETRIC_REPRESENTATION_CONTEXT"
        | b"GLOBAL_UNIT_ASSIGNED_CONTEXT"
        | b"GLOBAL_UNCERTAINTY_ASSIGNED_CONTEXT"
        | b"REPRESENTATION_CONTEXT"
        | b"CONVERSION_BASED_UNIT"
        | b"NAMED_UNIT"
        | b"LENGTH_UNIT"
        | b"SI_UNIT"
        | b"PLANE_ANGLE_UNIT"
        | b"SOLID_ANGLE_UNIT" => COMMON,
        b"MECHANICAL_DESIGN_GEOMETRIC_PRESENTATION_REPRESENTATION"
        | b"PRESENTATION_STYLE_ASSIGNMENT"
        | b"FILL_AREA_STYLE_COLOUR"
        | b"FILL_AREA_STYLE"
        | b"SURFACE_STYLE_FILL_AREA"
        | b"SURFACE_SIDE_STYLE"
        | b"SURFACE_STYLE_USAGE"
        | b"COLOUR_RGB"
        | b"DRAUGHTING_PRE_DEFINED_COLOUR"
        | b"DRAUGHTING_MODEL"
        | b"STYLED_ITEM"
        | b"OVER_RIDING_STYLED_ITEM" => STYLE,
        b"SHELL_BASED_SURFACE_MODEL" => SHELL,
        b"ADVANCED_FACE"
        | b"VERTEX_POINT"
        | b"EDGE_CURVE"
        | b"ORIENTED_EDGE"
        | b"CLOSED_SHELL"
        | b"OPEN_SHELL"
        | b"MANIFOLD_SOLID_BREP"
        | b"ORIENTED_CLOSED_SHELL"
        | b"BREP_WITH_VOIDS" => TOPO,
        b"EDGE_LOOP" | b"FACE_OUTER_BOUND" | b"FACE_BOUND" | b"TRIMMED_CURVE" => TRIM,
        b"B_SPLINE_CURVE_WITH_KNOTS"
        | b"B_SPLINE_SURFACE_WITH_KNOTS"
        | b"B_SPLINE_CURVE"
        | b"B_SPLINE_SURFACE"
        | b"RATIONAL_B_SPLINE_CURVE"
        | b"RATIONAL_B_SPLINE_SURFACE"
        | b"BOUNDED_CURVE"
        | b"BOUNDED_SURFACE" => SPLINE,
        b"PCURVE" | b"SEAM_CURVE" | b"SURFACE_CURVE" | b"DEFINITIONAL_REPRESENTATION" => PARAM,
        b"CARTESIAN_POINT"
        | b"DIRECTION"
        | b"VECTOR"
        | b"LINE"
        | b"AXIS2_PLACEMENT_3D"
        | b"AXIS2_PLACEMENT_2D"
        | b"CIRCLE"
        | b"ELLIPSE"
        | b"PLANE"
        | b"CYLINDRICAL_SURFACE"
        | b"CONICAL_SURFACE"
        | b"SPHERICAL_SURFACE"
        | b"TOROIDAL_SURFACE"
        | b"DEGENERATE_TOROIDAL_SURFACE"
        | b"SURFACE_OF_LINEAR_EXTRUSION"
        | b"SURFACE_OF_REVOLUTION"
        | b"GEOMETRIC_REPRESENTATION_ITEM"
        | b"REPRESENTATION_ITEM"
        | b"CURVE"
        | b"SURFACE" => GEOMETRY,
        _ => return None,
    })
}
struct Lex<'a> {
    bytes: &'a [u8],
    i: usize,
}
impl<'a> Lex<'a> {
    fn skip(&mut self) -> Option<()> {
        while let Some(c) = self.bytes.get(self.i) {
            if c.is_ascii_whitespace() {
                self.i += 1;
            } else if self.bytes[self.i..].starts_with(b"/*") {
                self.i += 2;
                self.i += self.bytes[self.i..].windows(2).position(|s| s == b"*/")? + 2;
            } else {
                break;
            }
        }
        Some(())
    }
    fn take(&mut self, s: &[u8]) -> Option<()> {
        self.skip()?;
        self.bytes[self.i..]
            .starts_with(s)
            .then(|| self.i += s.len())
    }
    fn num(&mut self) -> Option<u32> {
        let mut n = 0u32;
        while let Some(c @ b'0'..=b'9') = self.bytes.get(self.i) {
            n = n.checked_mul(10)?.checked_add((c - b'0') as u32)?;
            self.i += 1;
        }
        (n > 0 && n <= i32::MAX as u32).then_some(n)
    }
    fn name(&mut self) -> Option<&'a [u8]> {
        self.skip()?;
        let start = self.i;
        while self
            .bytes
            .get(self.i)
            .is_some_and(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || *c == b'_')
        {
            self.i += 1;
        }
        (start != self.i).then_some(&self.bytes[start..self.i])
    }
    fn string(&mut self, quote: u8) -> Option<()> {
        loop {
            let c = *self.bytes.get(self.i)?;
            self.i += 1;
            if c == quote {
                if quote != b'\'' || self.bytes.get(self.i) != Some(&quote) {
                    return Some(());
                }
                self.i += 1;
            } else if c == b'\\' {
                let rest = &self.bytes[self.i..];
                if rest.starts_with(b"\\") {
                    self.i += 1;
                } else if rest.starts_with(b"S\\") {
                    self.i += 3;
                }
            }
        }
    }
    // Do not match a protocol name embedded in a comment, another schema,
    // or a multi-schema list. The optional object identifier is numeric.
    fn schema(&mut self) -> Option<()> {
        self.take(b"(")?;
        self.take(b"(")?;
        self.take(b"'")?;
        let start = self.i;
        self.string(b'\'')?;
        let s = std::str::from_utf8(&self.bytes[start..self.i - 1]).ok()?;
        let name = if let Some((name, oid)) = s.split_once('{') {
            let oid = oid.trim_end().strip_suffix('}')?;
            if !oid.bytes().any(|c| c.is_ascii_digit())
                || !oid
                    .bytes()
                    .all(|c| c.is_ascii_digit() || c.is_ascii_whitespace())
            {
                return None;
            }
            name.trim_end()
        } else {
            s
        };
        if !matches!(
            name,
            "AP242_MANAGED_MODEL_BASED_3D_ENGINEERING_MIM_LF"
                | "AUTOMOTIVE_DESIGN"
                | "CONFIG_CONTROL_DESIGN"
        ) {
            return None;
        }
        self.take(b")")?;
        self.take(b")")
    }
    fn args(&mut self, refs: &mut Vec<u32>) -> Option<()> {
        self.take(b"(")?;
        let mut depth = 1;
        while depth > 0 {
            let c = *self.bytes.get(self.i)?;
            self.i += 1;
            match c {
                b'\'' | b'"' => self.string(c)?,
                b'/' => {
                    self.i -= 1;
                    if !self.bytes[self.i..].starts_with(b"/*") {
                        return None;
                    }
                    self.skip()?;
                }
                b'(' if depth < 256 => depth += 1,
                b')' => depth -= 1,
                b'#' if refs.len() < MAX_REFS => refs.push(self.num()?),
                b'(' | b'#' | b'@' | b'!' | b';' | b'=' | b'<' | b'>' => return None,
                _ => (),
            }
        }
        Some(())
    }
}
#[derive(Clone, Copy)]
struct Row {
    start: u32,
    end: u32,
    id: u32,
    ty: u32,
    first: u32,
}
struct Index {
    rows: Vec<Row>,
    refs: Vec<u32>,
}
impl Index {
    fn parse(bytes: &[u8]) -> Option<Self> {
        let mut l = Lex { bytes, i: 0 };
        l.take(b"ISO-10303-21;")?;
        l.take(b"HEADER;")?;
        for h in [b"FILE_DESCRIPTION".as_slice(), b"FILE_NAME", b"FILE_SCHEMA"] {
            l.take(h)?;
            if h == b"FILE_SCHEMA" {
                l.schema()?;
            } else {
                let mut empty = vec![];
                l.args(&mut empty)?;
                if !empty.is_empty() {
                    return None;
                }
            }
            l.take(b";")?;
        }
        l.take(b"ENDSEC;")?;
        l.take(b"DATA;")?;
        let mut rows = vec![];
        let mut refs = vec![];
        loop {
            l.skip()?;
            let start = l.i as u32;
            if l.bytes.get(l.i) != Some(&b'#') {
                break;
            }
            if rows.len() >= MAX_ROWS {
                return None;
            }
            l.i += 1;
            let id = l.num()?;
            l.take(b"=")?;
            l.skip()?;
            let complex = l.bytes.get(l.i) == Some(&b'(');
            if complex {
                l.i += 1;
            }
            let first = refs.len() as u32;
            let name = l.name()?;
            let mut ty = kind(name)?;
            l.args(&mut refs)?;
            if complex && name == b"REPRESENTATION_RELATIONSHIP" {
                if refs.len() != first as usize + 2 {
                    return None;
                }
                l.take(b"REPRESENTATION_RELATIONSHIP_WITH_TRANSFORMATION")?;
                l.args(&mut refs)?;
                l.take(b"SHAPE_REPRESENTATION_RELATIONSHIP")?;
                l.take(b"(")?;
                l.take(b")")?;
                l.take(b")")?;
                if refs.len() != first as usize + 3 {
                    return None;
                }
                ty = TRANSFORM;
            } else if complex {
                if !matches!(ty, COMMON | SPLINE) {
                    return None;
                }
                loop {
                    l.skip()?;
                    if l.bytes.get(l.i) == Some(&b')') {
                        l.i += 1;
                        break;
                    }
                    let part = l.name()?;
                    if !matches!(
                        (ty, kind(part)?),
                        (COMMON, COMMON) | (SPLINE, SPLINE | GEOMETRY)
                    ) {
                        return None;
                    }
                    l.args(&mut refs)?;
                }
            } else if name == b"REPRESENTATION_RELATIONSHIP" {
                return None;
            }
            if ty == SPLINE && name.windows(7).any(|w| w == b"SURFACE") {
                ty = NET;
            }
            l.take(b";")?;
            rows.push(Row {
                start,
                end: l.i as u32,
                id,
                ty,
                first,
            });
        }
        l.take(b"ENDSEC;")?;
        l.take(b"END-ISO-10303-21;")?;
        l.skip()?;
        if l.i != bytes.len() || rows.is_empty() {
            return None;
        }
        let highest = rows.iter().map(|r| r.id).max()? as usize;
        if highest > MAX_ROWS * 2 {
            return None;
        }
        let mut by_id = vec![u32::MAX; highest + 1];
        for (i, r) in rows.iter().enumerate() {
            if std::mem::replace(&mut by_id[r.id as usize], i as u32) != u32::MAX {
                return None;
            }
        }
        for v in &mut refs {
            *v = *by_id.get(*v as usize)?;
            if *v == u32::MAX {
                return None;
            }
        }
        Some(Self { rows, refs })
    }
    fn encode(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(4 + self.rows.len() * 20 + self.refs.len() * 4);
        out.extend((self.rows.len() as u32).to_le_bytes());
        for r in &self.rows {
            for v in [r.start, r.end, r.id, r.ty, r.first] {
                out.extend(v.to_le_bytes());
            }
        }
        for v in &self.refs {
            out.extend(v.to_le_bytes());
        }
        out
    }
    fn decode(data: &[u8], source: &[u8]) -> Option<Self> {
        let (words, rest) = data.as_chunks::<4>();
        if !rest.is_empty() {
            return None;
        }
        let mut it = words.iter().copied().map(u32::from_le_bytes);
        let n = it.next()? as usize;
        if !(1..=MAX_ROWS).contains(&n) || it.len().checked_sub(n * 5)? > MAX_REFS {
            return None;
        }
        let mut rows = Vec::with_capacity(n);
        let mut last = 0;
        let mut offset = 0;
        for _ in 0..n {
            let r = Row {
                start: it.next()?,
                end: it.next()?,
                id: it.next()?,
                ty: it.next()?,
                first: it.next()?,
            };
            if r.start < last
                || r.start >= r.end
                || source.get(r.start as usize) != Some(&b'#')
                || source.get((r.end - 1) as usize) != Some(&b';')
                || r.first < offset
                || !(COMMON..=PLACEMENT).contains(&r.ty)
                || r.id == 0
            {
                return None;
            }
            last = r.end;
            offset = r.first;
            rows.push(r);
        }
        if offset as usize > it.len() || rows[0].first != 0 {
            return None;
        }
        let refs: Vec<_> = it.collect();
        if refs.iter().any(|&i| i as usize >= n) {
            return None;
        }
        Some(Self { rows, refs })
    }
    fn deps(&self, i: usize) -> &[u32] {
        &self.refs[self.rows[i].first as usize
            ..self
                .rows
                .get(i + 1)
                .map_or(self.refs.len(), |r| r.first as usize)]
    }
}

pub(super) struct Plan {
    pub batches: Vec<Vec<u32>>,
    pub files: Vec<(PathBuf, String, u32)>,
    pub entities: u32,
}
impl Index {
    fn schedule(&self, readers: usize) -> Option<(Vec<Vec<u32>>, Vec<u8>)> {
        if !(2..=3).contains(&readers) {
            return None;
        }
        let n = self.rows.len();
        let mut parents = BTreeSet::new();
        let mut children = BTreeSet::new();
        let mut owner = BTreeMap::new();
        let mut links = vec![];
        let mut incoming = vec![0u32; n + 1];
        for (i, r) in self.rows.iter().enumerate() {
            let deps = self.deps(i);
            for &j in deps {
                incoming[j as usize + 1] += 1;
            }
            match r.ty {
                USAGE => {
                    let &[a, b] = deps else {
                        return None;
                    };
                    if self.rows[a as usize].ty != PD || self.rows[b as usize].ty != PD {
                        return None;
                    }
                    parents.insert(a);
                    children.insert(b);
                }
                SDR => {
                    let &[pds, rep] = deps else {
                        return None;
                    };
                    if self.rows[pds as usize].ty != PDS
                        || !matches!(self.rows[rep as usize].ty, SHAPE | GEOM)
                    {
                        return None;
                    }
                    let &[pd] = self.deps(pds as usize) else {
                        return None;
                    };
                    // Some writers link the product directly to a geometric
                    // representation, without an intermediate shape relationship.
                    if self.rows[rep as usize].ty == GEOM {
                        links.push((i, rep, rep));
                    }
                    if self.rows[pd as usize].ty != PD || owner.insert(rep, pd).is_some() {
                        return None;
                    }
                }
                LINK => {
                    let &[a, b] = deps else {
                        return None;
                    };
                    match (self.rows[a as usize].ty, self.rows[b as usize].ty) {
                        (SHAPE, GEOM) => links.push((i, a, b)),
                        (GEOM, SHAPE) => links.push((i, b, a)),
                        _ => return None,
                    }
                }
                _ => (),
            }
        }
        if links.len() < readers || links.len() > 65536 {
            return None;
        }
        // Reverse CSR is temporary. In particular, a shape relationship is an
        // *incoming* dependency, invisible to a forward walk from a product.
        for i in 1..=n {
            incoming[i] += incoming[i - 1];
        }
        let mut reverse = vec![0u32; self.refs.len()];
        for i in 0..n {
            for &j in self.deps(i) {
                let p = &mut incoming[j as usize];
                reverse[*p as usize] = i as u32;
                *p += 1;
            }
        }
        let inverse = |i: usize| {
            &reverse[if i == 0 { 0 } else { incoming[i - 1] as usize }..incoming[i] as usize]
        };
        let mut seen = vec![0u32; n];
        let mut jobs = vec![];
        let mut direct = BTreeMap::new();
        let mut assigned = BTreeSet::new();
        let mut stack = vec![];
        links.sort_unstable_by_key(|&(_, rep, _)| {
            owner.get(&rep).map(|&pd| self.rows[pd as usize].id)
        });
        for (link, rep, geom) in links {
            let pd = *owner.get(&rep)?;
            if rep == geom {
                // A product with its own children may require other inverse
                // links. Only separate direct leaf representations.
                if parents.contains(&pd) || !children.contains(&pd) {
                    return None;
                }
                direct.insert(geom, link);
            }
            if !assigned.insert(pd)
                || inverse(geom as usize).iter().any(|&v| {
                    v as usize != link
                        && !matches!(self.rows[v as usize].ty, STYLE | MAPPED)
                        && !(rep == geom && self.rows[v as usize].ty == TRANSFORM)
                })
            {
                return None;
            }
            let mut cost = 512u64;
            let mut original = 256u64;
            stack.push(geom);
            while let Some(x) = stack.pop() {
                let i = x as usize;
                let row = self.rows[i];
                if seen[i] != 0 {
                    if seen[i] != pd + 1 && !matches!(row.ty, COMMON | GEOMETRY | SPLINE | NET) {
                        return None;
                    }
                    continue;
                }
                seen[i] = pd + 1;
                let deps = self.deps(i);
                original += match row.ty {
                    TOPO | TRIM => 2,
                    SPLINE => deps.len() as u64,
                    NET => deps.len() as u64 * 4,
                    _ => 0,
                };
                cost += match row.ty {
                    TOPO | SHELL => 5,
                    TRIM => 8,
                    PARAM => 12,
                    SPLINE | NET => 8 + deps.len() as u64 * 4 + u64::from(row.end - row.start) / 24,
                    GEOMETRY | GEOM | COMMON => 1,
                    _ => return None,
                };
                stack.extend_from_slice(deps);
            }
            if children.contains(&pd) {
                let target = if parents.contains(&pd) { geom } else { pd };
                original -= original.saturating_sub(128 * 1024) / 3;
                jobs.push((
                    std::cmp::Reverse(original),
                    self.rows[pd as usize].id,
                    std::cmp::Reverse(cost),
                    self.rows[target as usize].id,
                    link,
                ));
            }
        }
        if jobs.len() < readers {
            return None;
        }
        jobs.sort_unstable();
        let mut batches = vec![Vec::new(); readers];
        let mut load = vec![0u64; readers];
        // A BinTools round trip can normalize a direction by an ulp. Preserve
        // exactly which targets cross the binary handoff. The primary OCCT
        // reader independently checks this set before accepting the plan.
        let mut masks = vec![0u8; n];
        let mut remote = vec![];
        for (std::cmp::Reverse(legacy), _, cost, label, link) in jobs {
            let slot = (0..readers).min_by_key(|&j| load[j])?;
            load[slot] += legacy;
            if slot == 0 {
                batches[0].push(label);
                masks[link] = 1;
            } else {
                remote.push((cost, label, link));
            }
        }
        remote.sort_unstable();
        load.fill(0);
        for (std::cmp::Reverse(cost), label, link) in remote {
            let slot = (1..readers).min_by_key(|&j| load[j])?;
            load[slot] += cost;
            batches[slot].push(label);
            masks[link] = 1 << slot;
        }
        if batches.iter().any(Vec::is_empty) {
            return None;
        }
        // Keep every usage, product, unit and representation context. When a
        // direct leaf is omitted its representation, SDR and associated placement
        // links must travel together. Styles are read by the complete primary.
        let all = (1u8 << readers) - 1;
        for (i, r) in self.rows.iter().enumerate() {
            match r.ty {
                COMMON | SHAPE | PDS | PD | USAGE => masks[i] = all,
                SDR if !direct.contains_key(&self.deps(i)[1]) => masks[i] = all,
                TRANSFORM => {
                    let &[a, b, _] = self.deps(i) else {
                        return None;
                    };
                    masks[i] = match (self.rows[a as usize].ty, self.rows[b as usize].ty) {
                        (SHAPE, SHAPE) => all,
                        (GEOM, SHAPE) => masks[*direct.get(&a)?],
                        (SHAPE, GEOM) => masks[*direct.get(&b)?],
                        _ => return None,
                    };
                }
                _ => (),
            }
        }
        for (i, r) in self.rows.iter().enumerate() {
            if r.ty == MAPPED
                && inverse(i)
                    .iter()
                    .any(|&j| !matches!(self.rows[j as usize].ty, MAPPED | STYLE))
            {
                return None;
            }
            if r.ty == PLACEMENT {
                let &[rel, pds] = self.deps(i) else {
                    return None;
                };
                if self.rows[rel as usize].ty != TRANSFORM || self.rows[pds as usize].ty != PDS {
                    return None;
                }
                masks[i] = masks[rel as usize];
            }
            if masks[i] != 0 {
                stack.push(i as u32);
            }
        }
        while let Some(x) = stack.pop() {
            let i = x as usize;
            if matches!(self.rows[i].ty, MAPPED | STYLE) {
                return None;
            }
            for &j in self.deps(i) {
                let j = j as usize;
                let m = masks[j] | masks[i];
                if m != masks[j] {
                    masks[j] = m;
                    stack.push(j as u32);
                }
            }
        }
        for (i, r) in self.rows.iter().enumerate() {
            if matches!(r.ty, TOPO | TRIM | GEOM | PARAM | SHELL)
                && (masks[i].count_ones() > 1
                    || inverse(i).iter().any(|&j| {
                        let j = j as usize;
                        !matches!(self.rows[j].ty, STYLE | MAPPED) && masks[j] != masks[i]
                    }))
            {
                return None;
            }
        }
        Some((batches, masks))
    }
}

pub(super) fn prepare(path: &Path, dir: &Path, readers: u32, store: &cache::Cache) -> Option<Plan> {
    let _timer = performance::span("step_index_ms");
    let budget = ResourceBudget::current();
    let size = path.metadata().ok()?.len();
    // Keep parser, CSR, snapshot and encoding scratch inside the primary
    // allowance. They are dropped before any OCCT process opens a file.
    if size > 192 * MIB || budget.memory_mb < 2048 {
        return None;
    }
    let bytes = std::fs::read(path).ok()?;
    let cached = store
        .load(KEY, 128 << 20)
        .and_then(|b| Index::decode(&b, &bytes));
    let hit = cached.is_some();
    let index = if let Some(index) = cached {
        performance::add("step_index_hits", 1.);
        index
    } else {
        Index::parse(&bytes)?
    };
    let (batches, masks) = index.schedule(readers as usize)?;
    if !hit
        && store.enabled()
        && let Ok(_guard) = store.lock()
    {
        let _ = store.store(KEY, &index.encode());
    }
    let mut files = vec![];
    for rank in 1..readers {
        let output = dir.join(format!("subset-{rank}.step"));
        let mut out = std::io::BufWriter::with_capacity(256 << 10, File::create(&output).ok()?);
        out.write_all(&bytes[..index.rows[0].start as usize]).ok()?;
        let mut count = 0;
        for (row, &mask) in index.rows.iter().zip(&masks) {
            if mask & (1 << rank) != 0 {
                out.write_all(&bytes[row.start as usize..row.end as usize])
                    .ok()?;
                out.write_all(b"\n").ok()?;
                count += 1;
            }
        }
        out.write_all(&bytes[index.rows.last()?.end as usize..])
            .ok()?;
        out.flush().ok()?;
        drop(out);
        let (digest, _) = handoff(&output, budget).ok()?;
        files.push((output, digest, count));
    }
    Some(Plan {
        batches,
        files,
        entities: index.rows.len() as u32,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn source(records: &str) -> Vec<u8> {
        format!("ISO-10303-21;HEADER;FILE_DESCRIPTION(('a;#8'),'2;1');FILE_NAME('it''s');FILE_SCHEMA(('CONFIG_CONTROL_DESIGN'));ENDSEC;DATA;{records}ENDSEC;END-ISO-10303-21;").into_bytes()
    }
    #[test]
    fn lexer_keeps_records_and_rejects_ambiguous_input() {
        let b = source(
            "#30=/* ; #8 */CARTESIAN_POINT('a''#9;',\n(1.,2.,3.));#5=(BOUNDED_CURVE()B_SPLINE_CURVE(1,(#30,#30))); ",
        );
        let idx = Index::parse(&b).unwrap();
        assert_eq!(idx.deps(1), [0, 0]);
        for schema in [
            "NOT_CONFIG_CONTROL_DESIGN",
            "CONFIG_CONTROL_DESIGN_EXTRA",
            "CONFIG_CONTROL_DESIGN','OTHER",
            "CONFIG_CONTROL_DESIGN {invalid}",
        ] {
            let file = String::from_utf8(b.clone())
                .unwrap()
                .replace("CONFIG_CONTROL_DESIGN", schema);
            assert!(Index::parse(file.as_bytes()).is_none());
        }
        let encoded = idx.encode();
        assert_eq!(Index::decode(&encoded, &b).unwrap().refs, [0, 0]);
        assert!(Index::decode(&encoded[1..], &b).is_none());
        for r in [
            "#1=LINE(#2);",
            "#1=LINE();#1=LINE();",
            "#1=UNKNOWN();",
            "#1=LINE();ENDSEC;DATA;",
            "#1=LINE('bad);",
            "#1=(BOUNDED_CURVE()UNKNOWN());",
            "#1=LINE();/*",
        ] {
            assert!(Index::parse(&source(r)).is_none(), "{r}");
        }
    }

    #[test]
    fn strings_comments_and_protocol_names_are_not_entity_references() {
        for schema in [
            "CONFIG_CONTROL_DESIGN",
            "AUTOMOTIVE_DESIGN { 1 0 10303 214 1 1 1 1 }",
            "AP242_MANAGED_MODEL_BASED_3D_ENGINEERING_MIM_LF {1 0 10303 442 4 1 4}",
        ] {
            let b = source(
                r"#31 = CARTESIAN_POINT('\\S\','\S\'' ,(#4,/*#9*/#4)); #4=DIRECTION('a'';#777',());",
            );
            let text = String::from_utf8(b)
                .unwrap()
                .replace("CONFIG_CONTROL_DESIGN", schema);
            let idx = Index::parse(text.as_bytes()).unwrap();
            assert_eq!(idx.deps(0), [1, 1]);
        }
    }
    fn assembly() -> String {
        let mut text = String::from(
            "#1=PRODUCT_DEFINITION(); #2=(LENGTH_UNIT()NAMED_UNIT(*)SI_UNIT(.MILLI.,.METRE.));",
        );
        for i in 1..=8 {
            text.push_str(&format!("#{i}0=PRODUCT_DEFINITION();#{i}1=PRODUCT_DEFINITION_SHAPE(#{i}0);#{i}2=SHAPE_REPRESENTATION('',(),#2);#{i}3=SHAPE_DEFINITION_REPRESENTATION(#{i}1,#{i}2);#{i}4=NEXT_ASSEMBLY_USAGE_OCCURRENCE('','','',#1,#{i}0,$);#{i}5=MANIFOLD_SOLID_BREP('',#{i}6);#{i}6=CLOSED_SHELL('',());#{i}7=ADVANCED_BREP_SHAPE_REPRESENTATION('',(#{i}5),#2);#{i}8=SHAPE_REPRESENTATION_RELATIONSHIP('','',#{i}2,#{i}7);"));
        }
        text
    }
    #[test]
    fn graph_reuse_preserves_closures_and_distinct_equal_products() {
        let b = source(&assembly());
        let idx = Index::parse(&b).unwrap();
        let compact = idx.encode();
        for workers in [2, 3] {
            let (batches, masks) = idx.schedule(workers).unwrap();
            assert_eq!(
                Index::decode(&compact, &b).unwrap().schedule(workers),
                Some((batches.clone(), masks.clone()))
            );
            assert_eq!(
                batches.iter().flatten().copied().collect::<BTreeSet<_>>(),
                (1..=8).map(|x| x * 10).collect()
            );
            assert_eq!(masks[1], (1 << workers) - 1);
            for (i, row) in idx.rows.iter().enumerate() {
                for &dep in idx.deps(i) {
                    assert_eq!(masks[i] & masks[dep as usize], masks[i]);
                }
                if row.ty == TOPO {
                    assert_eq!(masks[i].count_ones(), 1);
                }
            }
        }
        let mut bad = compact;
        let len = bad.len();
        bad[len - 4..].fill(255);
        assert!(Index::decode(&bad, &b).is_none());
    }
    #[test]
    fn unproven_inverse_graphs_cannot_be_partitioned() {
        for invalid in [
            assembly().replace(
                "#25=MANIFOLD_SOLID_BREP('',#26)",
                "#25=MANIFOLD_SOLID_BREP('',#16)",
            ),
            assembly().replace("#25=MANIFOLD_SOLID_BREP", "#25=MAPPED_ITEM"),
            assembly().replace(
                "#23=SHAPE_DEFINITION_REPRESENTATION(#21,#22)",
                "#23=SHAPE_DEFINITION_REPRESENTATION(#21,#12)",
            ),
            format!(
                "{}#101=SHAPE_REPRESENTATION_RELATIONSHIP('','',#22,#17);",
                assembly()
            ),
        ] {
            assert!(
                Index::parse(&source(&invalid))
                    .unwrap()
                    .schedule(2)
                    .is_none()
            );
        }
    }
}
