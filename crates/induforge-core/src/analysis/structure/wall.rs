use super::*;
use induforge_kernel::ProbeResult;

pub(in crate::analysis) struct Samples {
    pub(super) rows: Vec<Relation>,
    pub(super) summary: Json,
    pub(super) failed: usize,
    pub(super) uncovered: usize,
}
fn row(i: usize, r: ProbeResult) -> Relation {
    let id = format!("thickness/{}", i + 1);
    let success = r.is_ok();
    let (mut compact, members) = match r {
        Ok(s) => (json!(s), json!([s.face, s.exit_face])),
        Err(e) => (
            json!({"face":e.face,"point":e.point,"reason":e.reason}),
            json!([e.face]),
        ),
    };
    compact["id"] = json!(id);
    compact["type"] = json!("thickness");
    compact["method"] = json!("normal_material_interval");
    compact["status"] = json!(if success { "verified" } else { "uncertain" });
    Relation {
        permutation: None,
        id,
        kind: Kind::Thickness,
        compact,
        members,
        evidence: json!({"basis":"trimmed face normal, ordered intersections and classified material intervals","tolerance_mm":TOL.length}),
        check: None,
    }
}
fn measure<K: Kernel>(
    k: &K,
    s: &ValidatedSolid<K::Shape>,
    g: &Topology,
    face: Option<u32>,
    count: usize,
) -> Result<Samples> {
    let mut faces: Vec<_> = g
        .faces
        .iter()
        .map(|f| &f.face)
        .filter(|f| face.is_none_or(|x| x == f.id))
        .collect();
    faces.sort_by(|a, b| b.area.total_cmp(&a.area));
    let mut probes: Vec<_> = faces.iter().take(count).map(|f| (f.id, None)).collect();
    let mut taken = vec![1; faces.len()];
    // One point per face first. Allocate subsequent probes by area per sample.
    while probes.len() < count {
        let score = |i: usize| faces[i].area / (taken[i] + 1) as f64;
        let i = (0..faces.len())
            .max_by(|&a, &b| score(a).total_cmp(&score(b)))
            .unwrap();
        probes.push((faces[i].id, None));
        taken[i] += 1;
    }
    let results = k
        .thickness(s.shape(), 2. * norm(s.summary().size), &probes)
        .map_err(query_error)?;
    let mut covered = BTreeSet::new();
    let mut min = None;
    let mut max = None;
    let mut failed = 0;
    for r in &results {
        if let Ok(sample) = r {
            covered.insert(sample.face);
            let t = sample.thickness;
            min = Some(t.min(min.unwrap_or(t)));
            max = Some(t.max(max.unwrap_or(t)));
        } else {
            failed += 1;
        }
    }
    let missed: Vec<_> = faces
        .iter()
        .map(|f| f.id)
        .filter(|id| !covered.contains(id))
        .collect();
    // Include the two actual probes, not just scalar extrema. A full query
    // can then be replayed directly without scanning all evidence pages.
    let at = |value| {
        results
            .iter()
            .flatten()
            .find(|r| Some(r.thickness) == value)
    };
    let summary = json!({
        "status": if failed == count {"uncertain"} else {"verified"},
        "method":"normal_material_interval", "scope":"samples_only",
        "valid":count-failed, "failed":failed, "partial":failed>0 || !missed.is_empty(),
        "min_sampled":min, "max_sampled":max,
        "min_sample":at(min), "max_sample":at(max),
        "measured_faces":covered, "unmeasured_faces":missed,
    });
    Ok(Samples {
        summary,
        failed,
        uncovered: missed.len(),
        rows: results
            .into_iter()
            .enumerate()
            .map(|(i, r)| row(i, r))
            .collect(),
    })
}
pub(super) fn defaults<'a, K: Kernel>(
    cache: &'a Cache,
    k: &K,
    s: &ValidatedSolid<K::Shape>,
    g: &Topology,
) -> Result<&'a Samples> {
    if cache.samples.get().is_none() {
        let _ = cache.samples.set(measure(k, s, g, None, 64)?);
    }
    Ok(cache.samples.get().unwrap())
}
pub(super) fn direct<K: Kernel>(
    cache: &Cache,
    k: &K,
    s: &ValidatedSolid<K::Shape>,
    g: &Topology,
    path: &str,
    (face, point, samples): (Option<u32>, Option<Point3>, Option<usize>),
) -> Result<Json> {
    if let Some(id) = face
        && (id == 0 || id as usize > g.faces.len())
    {
        return Err(Error::selection(
            &format!("{path}/face/{id}"),
            0,
            std::iter::empty(),
            "inspect faces in the same solid",
        ));
    }
    if let Some(p) = point {
        let result = k
            .thickness(
                s.shape(),
                2. * norm(s.summary().size),
                &[(face.ok_or_else(|| invalid("point requires face"))?, Some(p))],
            )
            .map_err(query_error)?;
        let mut out = row(0, result.into_iter().next().unwrap()).compact;
        out.as_object_mut().unwrap().remove("id");
        return Ok(out);
    }
    let count = samples.unwrap_or(64);
    let local;
    let batch = if face.is_none() && count == 64 {
        defaults(cache, k, s, g)?
    } else {
        local = measure(k, s, g, face, count)?;
        &local
    };
    let mut out = batch.summary.clone();
    out["samples"] = Json::Array(
        batch
            .rows
            .iter()
            .map(|r| {
                let mut v = r.compact.clone();
                if face.is_some() || count != 64 {
                    v.as_object_mut().unwrap().remove("id");
                }
                v
            })
            .collect(),
    );
    Ok(out)
}
