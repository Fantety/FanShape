//! Shared routing metadata, not another parser. Serde and Query::parse own
//! the field contract. Each variant needs a route and a round-trip fixture.
use super::Query;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QueryScope {
    Design,
    Selection,
    Project,
    Sketch,
    Shape,
    External,
    Standalone,
}

#[derive(Clone, Copy, Debug)]
pub struct QuerySpec {
    pub kind: &'static str,
    pub scope: QueryScope,
    pub hint: &'static str,
}

pub(crate) const GENERAL: &str =
    "check query kind and fields in topic=inspection; omit unused fields, not null";
const SOURCE: &str = "supply a local param, let, template or part name and optional byte offset; see topic=parameters";
const EXPORT: &str = "supply file and query.kind=export; see topic=export";
const ACCEPTANCE: &str = "provide keepouts or checks with id, type, a, b (ordered parts for contact_chain); minimum for clearance or range for a measurement; see topic=validation";
const STUDY: &str = "provide cases with id and numeric set, checks, rigid names and/or interference:true; see topic=validation";
const TRIAL: &str = "provide candidates with id and numeric set, plus shared acceptance checks; see topic=validation";
const PATH: &str = "check trajectory, path and clearance fields; see topic=paths";
const REFERENCE: &str = "check occurrence ids, file digests and frame fields in topic=reference";
const SCENE: &str = "check definition, name, instance and pagination in topic=scene";
const MOTION: &str =
    "check drives, couplings, duration, steps, pairs and measurements; see topic=motion";
const SKETCH: &str =
    "supply name with instance for active projection, or code/file for a draft; see topic=sketches";
const STRUCTURE: &str = "check allowed fields and limits in topic=structure";

macro_rules! catalog {
    ($($variant:ident => $kind:literal, $scope:ident, $hint:ident;)+) => {
        impl Query {
            pub const CATALOG: &'static [QuerySpec] = &[$(QuerySpec {
                kind:$kind, scope:QueryScope::$scope, hint:$hint,
            }),+];
            pub fn spec(&self) -> QuerySpec {
                match self {
                    $(Self::$variant { .. } => QuerySpec { kind:$kind, scope:QueryScope::$scope, hint:$hint }),+
                }
            }
        }
    };
}

// Keep the discovery order stable for existing clients.
catalog! {
    Source => "source", Design, SOURCE;
    Assets => "assets", Project, GENERAL;
    AssetDiff => "asset_diff", Project, GENERAL;
    Definition => "definition", Design, GENERAL;
    Bom => "bom", Selection, GENERAL;
    Datums => "datums", Design, SCENE;
    Dependencies => "dependencies", Design, SCENE;
    Interfaces => "interfaces", Design, SCENE;
    Scene => "scene", Selection, SCENE;
    Assembly => "assembly", Design, GENERAL;
    Motion => "motion", Design, MOTION;
    Path => "path", Design, PATH;
    Distance => "distance", Design, GENERAL;
    Interference => "interference", Design, GENERAL;
    Sketch => "sketch", Sketch, SKETCH;
    Structure => "structure", Shape, STRUCTURE;
    Relations => "relations", Shape, STRUCTURE;
    Thickness => "thickness", Shape, STRUCTURE;
    Features => "features", Shape, GENERAL;
    Adjacency => "adjacency", Shape, GENERAL;
    Faces => "faces", Shape, GENERAL;
    Edges => "edges", Shape, GENERAL;
    Section => "section", Shape, GENERAL;
    Reference => "reference", External, REFERENCE;
    Compare => "compare", Standalone, REFERENCE;
    Reach => "reach", Standalone, PATH;
    Export => "export", External, EXPORT;
    Acceptance => "acceptance", Design, ACCEPTANCE;
    Trial => "trial", Design, TRIAL;
    Study => "study", Design, STUDY;
    Lighten => "lighten", Design, GENERAL;
    Tree => "tree", External, REFERENCE;
    Node => "node", External, REFERENCE;
    Batch => "batch", External, REFERENCE;
    Fit => "fit", Selection, SCENE;
}

impl Query {
    pub fn lookup(kind: &str) -> Option<&'static QuerySpec> {
        Self::CATALOG.iter().find(|spec| spec.kind == kind)
    }
    pub(crate) fn hint(kind: Option<&str>) -> &'static str {
        kind.and_then(Self::lookup)
            .map_or(GENERAL, |spec| spec.hint)
    }
}
