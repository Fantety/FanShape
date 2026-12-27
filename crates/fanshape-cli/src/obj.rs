//! World-space renderer handoff. Deserialize one object at a time, never an
//! entire scene tree. Publish neither file if even the last object is invalid.
use serde::{
    Deserialize, Deserializer,
    de::{DeserializeSeed, Error, IgnoredAny, MapAccess, SeqAccess, Visitor},
};
use serde_json::{Value, json};
use std::{
    fmt,
    fs::{self, File},
    io::{self, BufRead, BufReader, BufWriter, Write},
    path::Path,
};
type Triple = [f64; 3];
type Triangle = [Triple; 3];
fn normals<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Vec<Triangle>>, D::Error> {
    Vec::deserialize(d).map(Some)
}
#[derive(Deserialize)]
struct Item {
    name: String,
    color_rgb: [u8; 3],
    triangles: Vec<Triangle>,
    #[serde(default, deserialize_with = "normals")]
    normals: Option<Vec<Triangle>>,
}
struct Output {
    obj: BufWriter<File>,
    mtl: BufWriter<File>,
    count: usize,
    facets: usize,
}
impl Output {
    fn write(&mut self, item: Item) -> io::Result<()> {
        self.count += 1;
        let i = self.count;
        let label = item.name.replace(
            |c: char| !c.is_ascii_alphanumeric() && c != '_' && c != '-',
            "_",
        );
        let [r, g, b] = item.color_rgb.map(|v| f64::from(v) / 255.);
        writeln!(self.obj, "o {i}_{label}\nusemtl material_{i}")?;
        writeln!(self.mtl, "newmtl material_{i}\nKd {r} {g} {b}")?;
        if item.triangles.is_empty()
            || item
                .normals
                .as_ref()
                .is_some_and(|ns| ns.len() != item.triangles.len())
        {
            return Err(io::Error::other("empty mesh or inconsistent normals"));
        }
        for (index, tri) in item.triangles.iter().enumerate() {
            for [x, y, z] in tri {
                writeln!(self.obj, "v {x} {y} {z}")?;
            }
            if let Some(ns) = &item.normals {
                for [x, y, z] in ns[index] {
                    if (x * x + y * y + z * z - 1.).abs() > 1e-5 {
                        return Err(io::Error::other("expected unit normal"));
                    }
                    writeln!(self.obj, "vn {x} {y} {z}")?;
                }
                writeln!(self.obj, "f -3//-3 -2//-2 -1//-1")?;
            } else {
                writeln!(self.obj, "f -3 -2 -1")?;
            }
            self.facets += 1;
        }
        Ok(())
    }
}
impl<'de> DeserializeSeed<'de> for &mut Output {
    type Value = ();
    fn deserialize<D: Deserializer<'de>>(self, d: D) -> Result<(), D::Error> {
        d.deserialize_seq(self)
    }
}
impl<'de> Visitor<'de> for &mut Output {
    type Value = ();
    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("world-space .fscene")
    }
    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<(), A::Error> {
        while let Some(item) = seq.next_element::<Item>()? {
            self.write(item).map_err(A::Error::custom)?;
        }
        Ok(())
    }
    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<(), A::Error> {
        let mut seen = std::collections::BTreeSet::new();
        while let Some(key) = map.next_key::<String>()? {
            if !seen.insert(key.clone()) {
                return Err(A::Error::custom("duplicate scene key"));
            }
            let valid = match key.as_str() {
                "objects" => {
                    map.next_value_seed(&mut *self)?;
                    self.count > 0
                }
                "schema" => matches!(
                    map.next_value::<String>()?.as_str(),
                    "fanshape.render_scene.v1" | "fanshape.render_scene.v2"
                ),
                "units" => map.next_value::<String>()? == "mm",
                "up" => map.next_value::<String>()? == "z",
                "geometry_space" => map.next_value::<String>()? == "world",
                "handedness" => map.next_value::<String>()? == "right",
                _ => {
                    map.next_value::<IgnoredAny>()?;
                    true
                }
            };
            if !valid {
                return Err(A::Error::custom(format!("invalid scene {key}")));
            }
        }
        for k in [
            "schema",
            "units",
            "up",
            "geometry_space",
            "handedness",
            "objects",
        ] {
            if !seen.contains(k) {
                return Err(A::Error::missing_field(k));
            }
        }
        Ok(())
    }
}
pub fn convert(scene: &Path, destination: &Path) -> io::Result<Value> {
    if !scene
        .extension()
        .is_some_and(|s| s.eq_ignore_ascii_case("fscene"))
        || destination.try_exists()?
    {
        return Err(io::Error::other(
            "expected .fscene and a new destination directory",
        ));
    }
    let mut input = BufReader::new(File::open(scene)?);
    if input.fill_buf()?.starts_with(&[0xef, 0xbb, 0xbf]) {
        input.consume(3)
    }
    let dir = destination
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    fs::create_dir_all(dir)?;
    let stage = tempfile::tempdir_in(dir)?;
    let mut out = Output {
        obj: BufWriter::new(File::create(stage.path().join("scene.obj"))?),
        mtl: BufWriter::new(File::create(stage.path().join("scene.mtl"))?),
        count: 0,
        facets: 0,
    };
    writeln!(out.obj, "mtllib scene.mtl")?;
    let mut de = serde_json::Deserializer::from_reader(input);
    (&mut de).deserialize_map(&mut out)?;
    de.end()?;
    out.obj.flush()?;
    out.mtl.flush()?;
    let result = json!({"objects":out.count,"triangles":out.facets,"destination":destination});
    drop(out);
    if destination.try_exists()? {
        return Err(io::Error::other("destination exists"));
    }
    fs::rename(stage.path(), destination)?;
    Ok(result)
}
