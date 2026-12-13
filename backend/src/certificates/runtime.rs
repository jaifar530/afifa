// SPDX-License-Identifier: AGPL-3.0-or-later

//! What the certificate endpoints share in the running server (`AppState::certificates`): the
//! settings, the render pool (2.4 rule 10), the in-memory image caches (rule 9: originals up to
//! 64 MB, scaled preview copies made once per image and size), the per-client limit of the
//! public verification endpoint (section 7) and the font samples.

use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use sqlx::PgPool;
use uuid::Uuid;

use super::assets::{scale_for, scaled_copy};
use super::doc::CertificateDoc;
use super::render::{Asset, AssetMap, RenderPool};
use super::settings::CertificateSettings;
use crate::login_limiter::FailureCounter;

/// Bytes of original images kept in memory.
pub const ORIGINALS_CACHE_BYTES: usize = 64 * 1024 * 1024;
/// Bytes of scaled copies kept in memory.
pub const SCALED_CACHE_BYTES: usize = 32 * 1024 * 1024;
/// Public verification requests allowed per client in [`VERIFY_WINDOW`].
pub const VERIFY_PER_MINUTE: usize = 30;
pub const VERIFY_WINDOW: Duration = Duration::from_secs(60);

/// An image with its stored size.
#[derive(Debug, Clone)]
pub struct CachedAsset {
    pub asset: Asset,
    pub width: u32,
    pub height: u32,
}

/// A small least-recently-used cache bounded by bytes.
struct ByteCache<K> {
    map: HashMap<K, (CachedAsset, u64)>,
    bytes: usize,
    budget: usize,
    tick: u64,
}

impl<K: std::hash::Hash + Eq + Clone> ByteCache<K> {
    fn new(budget: usize) -> Self {
        Self {
            map: HashMap::new(),
            bytes: 0,
            budget,
            tick: 0,
        }
    }

    fn get(&mut self, key: &K) -> Option<CachedAsset> {
        self.tick += 1;
        let tick = self.tick;
        self.map.get_mut(key).map(|(v, t)| {
            *t = tick;
            v.clone()
        })
    }

    fn put(&mut self, key: K, value: CachedAsset) {
        let size = value.asset.bytes.len();
        if size > self.budget || self.map.contains_key(&key) {
            return;
        }
        while self.bytes + size > self.budget {
            let Some(oldest) = self
                .map
                .iter()
                .min_by_key(|(_, (_, t))| *t)
                .map(|(k, _)| k.clone())
            else {
                break;
            };
            if let Some((v, _)) = self.map.remove(&oldest) {
                self.bytes -= v.asset.bytes.len();
            }
        }
        self.tick += 1;
        self.bytes += size;
        self.map.insert(key, (value, self.tick));
    }

    fn len(&self) -> usize {
        self.map.len()
    }
}

#[derive(Debug, thiserror::Error)]
pub enum LoadError {
    #[error("asset {0} does not exist")]
    Missing(Uuid),
    #[error("database: {0}")]
    Db(#[from] sqlx::Error),
}

pub struct CertificateRuntime {
    pub settings: CertificateSettings,
    pub pool: RenderPool,
    originals: Mutex<ByteCache<Uuid>>,
    scaled: Mutex<ByteCache<(Uuid, u32)>>,
    verify: FailureCounter,
    /// `GET /certificate-fonts` samples, rendered once.
    pub font_samples: tokio::sync::OnceCell<Vec<(&'static str, String)>>,
}

impl CertificateRuntime {
    pub fn new(settings: CertificateSettings) -> Self {
        Self {
            settings,
            pool: RenderPool::new(settings.render_concurrency),
            originals: Mutex::new(ByteCache::new(ORIGINALS_CACHE_BYTES)),
            scaled: Mutex::new(ByteCache::new(SCALED_CACHE_BYTES)),
            verify: FailureCounter::new(VERIFY_PER_MINUTE, VERIFY_WINDOW),
            font_samples: tokio::sync::OnceCell::new(),
        }
    }

    /// Counts one public verification request from `ip`; false when the client is over the
    /// limit (the request is not counted then).
    pub fn allow_verify(&self, ip: IpAddr) -> bool {
        self.allow_verify_at(ip, Instant::now())
    }

    pub fn allow_verify_at(&self, ip: IpAddr, now: Instant) -> bool {
        let key = crate::registration::rate_limit_key(ip).to_string();
        if self.verify.blocked_at(&key, now) {
            return false;
        }
        self.verify.record_at(&key, now);
        true
    }

    /// Drops expired verification counts (called once a minute).
    pub fn prune(&self, now: Instant) {
        self.verify.prune_at(now);
    }

    /// Number of cached originals and scaled copies (tests).
    pub fn cache_counts(&self) -> (usize, usize) {
        let o = self
            .originals
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .len();
        let s = self.scaled.lock().unwrap_or_else(|e| e.into_inner()).len();
        (o, s)
    }

    /// The original images with these ids, from the cache or the database. An id with no row
    /// is [`LoadError::Missing`].
    pub async fn originals(
        &self,
        db: &PgPool,
        ids: &[Uuid],
    ) -> Result<HashMap<Uuid, CachedAsset>, LoadError> {
        let mut out = HashMap::new();
        let mut missing = Vec::new();
        {
            let mut cache = self.originals.lock().unwrap_or_else(|e| e.into_inner());
            for id in ids {
                match cache.get(id) {
                    Some(a) => {
                        out.insert(*id, a);
                    }
                    None => missing.push(*id),
                }
            }
        }
        if missing.is_empty() {
            return Ok(out);
        }
        let rows: Vec<(Uuid, Vec<u8>, i32, i32)> = sqlx::query_as(
            "SELECT id, data, width_px, height_px FROM certificate_assets WHERE id = ANY($1)",
        )
        .bind(&missing)
        .fetch_all(db)
        .await?;
        let mut cache = self.originals.lock().unwrap_or_else(|e| e.into_inner());
        for (id, data, w, h) in rows {
            let Some(asset) = Asset::from_bytes(data) else {
                continue;
            };
            let cached = CachedAsset {
                asset,
                width: w.max(0) as u32,
                height: h.max(0) as u32,
            };
            cache.put(id, cached.clone());
            out.insert(id, cached);
        }
        for id in missing {
            if !out.contains_key(&id) {
                return Err(LoadError::Missing(id));
            }
        }
        Ok(out)
    }

    /// The images a document needs. With `scale_to_px`, each image larger than needed for a
    /// page drawn that many pixels wide is replaced by a scaled-down copy (previews and
    /// thumbnails, rule 9); without it, the originals (downloads).
    pub async fn assets_for(
        &self,
        db: &PgPool,
        doc: &CertificateDoc,
        scale_to_px: Option<u32>,
    ) -> Result<Arc<AssetMap>, LoadError> {
        let ids = doc.asset_ids();
        let originals = self.originals(db, &ids).await?;
        let mut map = AssetMap::new();
        let Some(page_px) = scale_to_px else {
            for (id, a) in originals {
                map.insert(id, a.asset);
            }
            return Ok(Arc::new(map));
        };
        let page_px_h = ((page_px as f64) * doc.page.height_mm / doc.page.width_mm.max(1.0))
            .round()
            .max(1.0) as u32;
        for (id, a) in originals {
            let Some((sw, sh)) = scale_for(a.width, a.height, page_px, page_px_h) else {
                map.insert(id, a.asset);
                continue;
            };
            let hit = self
                .scaled
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .get(&(id, sw));
            if let Some(copy) = hit {
                map.insert(id, copy.asset);
                continue;
            }
            let source = a.asset.clone();
            let made = self
                .pool
                .run(move || {
                    Ok(scaled_copy(&source.bytes, source.kind, sw, sh)
                        .ok()
                        .and_then(Asset::from_bytes))
                })
                .await
                .ok()
                .flatten();
            match made {
                Some(copy) => {
                    self.scaled.lock().unwrap_or_else(|e| e.into_inner()).put(
                        (id, sw),
                        CachedAsset {
                            asset: copy.clone(),
                            width: sw,
                            height: sh,
                        },
                    );
                    map.insert(id, copy);
                }
                // The original still draws correctly, only slower.
                None => {
                    map.insert(id, a.asset);
                }
            }
        }
        Ok(Arc::new(map))
    }

    /// Forgets an image (deleted).
    pub fn forget(&self, id: Uuid) {
        let mut o = self.originals.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((v, _)) = o.map.remove(&id) {
            o.bytes -= v.asset.bytes.len();
        }
        drop(o);
        let mut s = self.scaled.lock().unwrap_or_else(|e| e.into_inner());
        let keys: Vec<(Uuid, u32)> = s.map.keys().filter(|k| k.0 == id).cloned().collect();
        for k in keys {
            if let Some((v, _)) = s.map.remove(&k) {
                s.bytes -= v.asset.bytes.len();
            }
        }
    }
}

/// Drops expired verification counts once a minute.
pub fn spawn_pruning(runtime: Arc<CertificateRuntime>) {
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(crate::login_limiter::PRUNE_INTERVAL);
        loop {
            interval.tick().await;
            runtime.prune(Instant::now());
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::certificates::render::AssetKind;

    fn cached(n: usize) -> CachedAsset {
        CachedAsset {
            asset: Asset {
                kind: AssetKind::Png,
                bytes: Arc::new(vec![0u8; n]),
            },
            width: 1,
            height: 1,
        }
    }

    #[test]
    fn byte_cache_evicts_the_least_recently_used() {
        let mut c: ByteCache<u32> = ByteCache::new(100);
        c.put(1, cached(40));
        c.put(2, cached(40));
        assert!(c.get(&1).is_some()); // 1 is now newer than 2
        c.put(3, cached(40)); // evicts 2
        assert!(c.get(&2).is_none());
        assert!(c.get(&1).is_some() && c.get(&3).is_some());
        assert_eq!(c.bytes, 80);
        c.put(4, cached(101)); // larger than the budget: not kept
        assert!(c.get(&4).is_none());
        assert_eq!(c.len(), 2);
    }

    #[test]
    fn verification_limit_is_per_client_and_per_minute() {
        let rt = CertificateRuntime::new(CertificateSettings::default());
        let a: IpAddr = "198.51.100.7".parse().unwrap();
        let b: IpAddr = "198.51.100.8".parse().unwrap();
        let t0 = Instant::now();
        for i in 0..VERIFY_PER_MINUTE {
            assert!(rt.allow_verify_at(a, t0), "request {i}");
        }
        assert!(!rt.allow_verify_at(a, t0));
        assert!(rt.allow_verify_at(b, t0));
        assert!(rt.allow_verify_at(a, t0 + Duration::from_secs(61)));
        rt.prune(t0 + Duration::from_secs(200));
    }
}
