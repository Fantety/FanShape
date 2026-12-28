use crate::diagnostic::classified;
use fanshape_kernel::{Kernel, ShapeSummary, ValidationReport};
use fanshape_lang::Result;
use std::rc::Rc;

type BoundsCache =
    std::cell::RefCell<std::collections::HashMap<[[u64; 3]; 2], [fanshape_kernel::Point3; 2]>>;
/// Only the commit gate can construct one. No unchecked kernel shape can be
/// inserted into the part table, including on worker replay or undo.
#[derive(Clone)]
pub(crate) struct ValidatedSolid<S> {
    shape: S,
    summary: ShapeSummary,
    report: Rc<ValidationReport>,
    rotations: Rc<BoundsCache>,
}
impl<S> ValidatedSolid<S> {
    pub fn check<K: Kernel<Shape = S>>(k: &K, shape: S, feature_count: usize) -> Result<Self> {
        let measured = k.measure(&shape, true);
        Self::checked(k, shape, feature_count, measured)
    }
    pub(super) fn checked<K: Kernel<Shape = S>>(
        k: &K,
        shape: S,
        feature_count: usize,
        measured: fanshape_kernel::Result<(ShapeSummary, fanshape_kernel::MeasurementReport)>,
    ) -> Result<Self> {
        let (summary, measurement) = measured.map_err(|s| classified("E_INVALID_SOLID", s))?;
        fanshape_inspect::validate(&summary).map_err(|s| classified("E_INVALID_SOLID", s))?;
        fanshape_inspect::check_measurement(&summary, &measurement)
            .map_err(|s| classified("E_MEASUREMENT", s))?;
        let report = ValidationReport {
            warning_sources: vec![],
            fits: vec![],
            lighten: vec![],
            measurement,
            self_intersection_checked: true,
            feature_count,
            warnings: k.warnings(&shape),
        };
        Ok(Self {
            shape,
            summary,
            report: Rc::new(report),
            rotations: Default::default(),
        })
    }
    /// Rigid placement preserves validity and integral measures. Only the world
    /// extent of a rotated solid needs a new exact bounds calculation.
    pub fn placed<K: Kernel<Shape = S>>(
        &self,
        k: &K,
        shape: S,
        pose: fanshape_kernel::geometry::Frame,
    ) -> Result<Self> {
        let mut summary = self.summary.clone();
        summary.centroid = pose.transform(summary.centroid);
        if pose.u() == [1., 0., 0.] && pose.v() == [0., 1., 0.] {
            summary.bbox = summary.bbox.map(|p| pose.transform(p));
        } else {
            use fanshape_kernel::geometry::{along, sub};
            let key = [pose.u(), pose.v()].map(|v| v.map(f64::to_bits));
            let mut rotations = self.rotations.borrow_mut();
            let bounds = match rotations.entry(key) {
                std::collections::hash_map::Entry::Occupied(e) => *e.get(),
                std::collections::hash_map::Entry::Vacant(e) => {
                    let _t = crate::performance::span("rotation_bounds_ms");
                    crate::performance::add("rotation_bounds", 1.);
                    let rotation =
                        fanshape_kernel::geometry::Frame::new([0.; 3], pose.u(), pose.v()).unwrap();
                    let b = k
                        .occurrence(&self.shape, rotation)
                        .and_then(|s| k.exact_bounds(&s))
                        .map_err(|e| classified("E_INVALID_SOLID", e))?;
                    *e.insert(b)
                }
            };
            summary.bbox = bounds.map(|p| along(p, pose.origin(), 1.));
            summary.size = sub(bounds[1], bounds[0]);
        }
        fanshape_inspect::validate(&summary).map_err(|e| classified("E_INVALID_SOLID", e))?;
        Ok(Self {
            shape,
            summary,
            report: self.report.clone(),
            rotations: Default::default(),
        })
    }
    /// Re-integrating a located shape need not reproduce the low bits of its
    /// analytic rigid transform. Topology counts must still match exactly.
    pub fn agrees_after_placement(&self, other: &Self) -> bool {
        use fanshape_kernel::TOL;
        let (a, b) = (&self.summary, &other.summary);
        if (a.solids, a.faces, a.edges) != (b.solids, b.faces, b.edges) {
            return false;
        }
        let same_measure =
            |x: f64, y: f64, abs: f64| (x - y).abs() <= abs + TOL.relative * x.max(y);
        same_measure(a.volume, b.volume, TOL.volume)
            && same_measure(a.area, b.area, TOL.area)
            && (0..3).all(|i| {
                let scale = a.bbox[0][i].abs().max(a.bbox[1][i].abs());
                let tol = TOL.position(scale);
                (a.size[i] - b.size[i]).abs() <= tol
                    && (a.centroid[i] - b.centroid[i]).abs() <= tol
                    && (a.bbox[0][i] - b.bbox[0][i]).abs() <= tol
                    && (a.bbox[1][i] - b.bbox[1][i]).abs() <= tol
            })
    }
    pub fn with_features(
        mut self,
        fits: Vec<fanshape_kernel::FitReport>,
        lighten: Vec<fanshape_kernel::LightenReport>,
        sources: Vec<fanshape_kernel::FeatureWarning>,
    ) -> Self {
        let report = Rc::make_mut(&mut self.report);
        report.warning_sources = sources;
        report.fits = fits;
        report.lighten = lighten;
        self
    }
    pub fn shape(&self) -> &S {
        &self.shape
    }
    pub fn summary(&self) -> &ShapeSummary {
        &self.summary
    }
    pub fn report(&self) -> &ValidationReport {
        &self.report
    }
}
