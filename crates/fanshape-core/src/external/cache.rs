//! Explicit, content-addressed blocks. A failed read is a miss; never publish
//! partial metadata, and never deserialize native bytes before checking them.
use super::*;
use crate::performance;
use std::io::{self, BufReader};
const SCHEMA: &str = "cad-3-occt802-mm-fine005";
#[derive(Clone)]
pub(super) struct Cache(Option<PathBuf>);
impl Cache {
    pub fn new(digest: &str, ext: &str) -> Self {
        Self(performance::cache().map(|base| base.join(SCHEMA).join(format!("{ext}-{digest}"))))
    }
    pub fn node(mut self, path: &[u32]) -> Self {
        if !path.is_empty()
            && let Some(dir) = &mut self.0
        {
            let node = Sha256::digest(
                path.iter()
                    .flat_map(|v| v.to_le_bytes())
                    .collect::<Vec<_>>(),
            );
            let base = dir.file_name().unwrap().to_string_lossy();
            dir.set_file_name(format!("{base}-node2-{node:x}"));
        }
        self
    }
    pub fn partitioned(mut self, readers: u32) -> Self {
        if readers > 1
            && let Some(dir) = &mut self.0
        {
            // Never combine shapes from different partition generations.
            // A completed legacy catalog remains independently readable.
            let base = dir.file_name().unwrap().to_string_lossy();
            let legacy = dir.with_file_name(format!("{base}-browse-v3-{readers}"));
            let current = dir.with_file_name(format!("{base}-browse-v4-{readers}"));
            *dir = if !current.join("index").is_file() && legacy.join("index").is_file() {
                legacy
            } else {
                current
            };
        }
        self
    }
    pub fn quick(mut self) -> Self {
        if let Some(dir) = &mut self.0 {
            let mut name = dir.file_name().unwrap().to_os_string();
            name.push("-quick05");
            dir.set_file_name(name);
        }
        self
    }
    pub fn payload_bytes(&self, key: &str) -> Option<usize> {
        let bytes = self.0.as_ref()?.join(key).metadata().ok()?.len();
        usize::try_from(bytes).ok()?.checked_sub(32)
    }
    pub fn enabled(&self) -> bool {
        self.0.is_some()
    }
    pub fn lock(&self) -> Result<Option<File>> {
        self.lock_file("build.lock")
    }
    pub fn mesh_lock(&self) -> Result<Option<File>> {
        self.lock_file("mesh.lock")
    }
    fn lock_file(&self, key: &str) -> Result<Option<File>> {
        let Some(dir) = &self.0 else { return Ok(None) };
        std::fs::create_dir_all(dir).map_err(asset_error)?;
        let f = File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(dir.join(key))
            .map_err(asset_error)?;
        f.lock().map_err(asset_error)?;
        Ok(Some(f))
    }
    fn hash(&self, key: &str, bytes: &[u8]) -> [u8; 32] {
        let mut h = self.header(key);
        h.update(bytes);
        h.finalize().into()
    }
    fn header(&self, key: &str) -> Sha256 {
        let mut h = Sha256::new();
        h.update(SCHEMA);
        h.update(
            self.0
                .as_ref()
                .unwrap()
                .file_name()
                .unwrap()
                .as_encoded_bytes(),
        );
        h.update(key);
        h
    }
    pub fn load(&self, key: &str, limit: usize) -> Option<Vec<u8>> {
        let path = self.0.as_ref()?.join(key);
        let _timer = performance::span("cache_read_ms");
        let result = (|| {
            let mut f = BufReader::new(File::open(path).ok()?);
            let meta = f.get_ref().metadata().ok()?;
            let len = usize::try_from(meta.len()).ok()?.checked_sub(32)?;
            if !meta.is_file() || len > limit {
                return None;
            }
            let mut check = [0; 32];
            f.read_exact(&mut check).ok()?;
            let mut bytes = vec![0; len];
            f.read_exact(&mut bytes).ok()?;
            if self.hash(key, &bytes) != check {
                return None;
            }
            Some(bytes)
        })();
        performance::add(
            if result.is_some() {
                "cache_hits"
            } else {
                "cache_misses"
            },
            1.,
        );
        result
    }
    pub fn restore<K: Kernel>(&self, k: &K, id: u32, limit: usize) -> Option<K::Shape> {
        let data = self.load(&format!("shape-{id}"), limit)?;
        let mut tmp = tempfile::NamedTempFile::new().ok()?;
        tmp.write_all(&data).ok()?;
        let shape = k.read_binary(&tmp.into_temp_path()).ok()?;
        performance::add("definitions_restored", 1.);
        Some(shape)
    }
    pub fn json<T: serde::de::DeserializeOwned>(&self, key: &str) -> Option<T> {
        serde_json::from_slice(
            &self.load(key, fanshape_lang::ResourceBudget::current().bytes() / 32)?,
        )
        .ok()
    }
    // Large blocks do not need to fit in an individual lane's reservation.
    // Hash while copying, then fill the header before the atomic rename.
    pub fn store_file(&self, key: &str, file: &Path, reservation: usize) -> Result<()> {
        use std::io::{Seek, SeekFrom};
        let Some(dir) = &self.0 else { return Ok(()) };
        if std::fs::metadata(file).map_err(asset_error)?.len() <= reservation.min(1 << 20) as u64 {
            return self.store(key, &std::fs::read(file).map_err(asset_error)?);
        }
        let _timer = performance::span("cache_write_ms");
        let mut hash = self.header(key);
        let mut input = File::open(file).map_err(asset_error)?;
        let mut tmp = tempfile::NamedTempFile::new_in(dir).map_err(asset_error)?;
        tmp.seek(SeekFrom::Start(32)).map_err(asset_error)?;
        let mut buf = vec![0; 256 * 1024];
        let mut size = 32;
        loop {
            let n = input.read(&mut buf).map_err(asset_error)?;
            if n == 0 {
                break;
            }
            hash.update(&buf[..n]);
            tmp.write_all(&buf[..n]).map_err(asset_error)?;
            size += n;
        }
        tmp.rewind().map_err(asset_error)?;
        tmp.write_all(&hash.finalize()).map_err(asset_error)?;
        tmp.persist(dir.join(key))
            .map_err(|e| asset_error(e.error))?;
        performance::add("cache_written_bytes", size as f64);
        Ok(())
    }
    pub fn store(&self, key: &str, bytes: &[u8]) -> Result<()> {
        let Some(dir) = &self.0 else { return Ok(()) };
        let _timer = performance::span("cache_write_ms");
        let write = || -> io::Result<()> {
            std::fs::create_dir_all(dir)?;
            let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
            tmp.write_all(&self.hash(key, bytes))?;
            tmp.write_all(bytes)?;
            tmp.persist(dir.join(key)).map_err(|e| e.error)?;
            Ok(())
        };
        write().map_err(asset_error)?;
        performance::add("cache_written_bytes", (bytes.len() + 32) as f64);
        Ok(())
    }
}
