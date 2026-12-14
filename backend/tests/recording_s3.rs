// SPDX-License-Identifier: AGPL-3.0-or-later
//! AF-008: the S3 store against a real S3 server (a throwaway Garage).
//!
//! Runs only when these are set (otherwise it prints a note and passes):
//!   TEST_S3_ENDPOINT          e.g. http://localhost:39007 (the backend's own calls)
//!   TEST_S3_PUBLIC_ENDPOINT   optional: signed links are made for this host and fetched
//!                             through it, e.g. a Caddy with the /afifa-recordings/ route
//!                             (deploy/docker/Caddyfile.dev); default TEST_S3_ENDPOINT
//!   TEST_S3_ACCESS_KEY_ID, TEST_S3_SECRET_ACCESS_KEY
//!   TEST_S3_BUCKET            default afifa-recordings
//!   TEST_S3_REGION            default garage
//!
//! A throwaway Garage for it:
//!   docker run -d --name af007-garage -p 127.0.0.1:39007:3900 \
//!     -v "$PWD/deploy/dev/garage.toml:/etc/garage.toml:ro" --env-file <file with GARAGE_*> \
//!     dxflrs/garage:v2.6.0 /garage server --single-node --default-bucket

use std::time::Duration;

use maqraa::config::S3Config;
use maqraa::storage::{RecordingStore, S3Store, StoreError};
use rusty_s3::{Bucket, Credentials, S3Action, UrlStyle};

fn s3_config() -> Option<S3Config> {
    let get = |k: &str| std::env::var(k).ok().filter(|v| !v.trim().is_empty());
    let Some(endpoint) = get("TEST_S3_ENDPOINT") else {
        eprintln!("TEST_S3_ENDPOINT not set: skipping the live S3 test");
        return None;
    };
    Some(S3Config {
        egress_endpoint: endpoint.clone(),
        public_endpoint: get("TEST_S3_PUBLIC_ENDPOINT").unwrap_or_else(|| endpoint.clone()),
        endpoint,
        region: get("TEST_S3_REGION").unwrap_or_else(|| "garage".into()),
        bucket: get("TEST_S3_BUCKET").unwrap_or_else(|| "afifa-recordings".into()),
        access_key_id: get("TEST_S3_ACCESS_KEY_ID").expect("TEST_S3_ACCESS_KEY_ID"),
        secret_access_key: get("TEST_S3_SECRET_ACCESS_KEY").expect("TEST_S3_SECRET_ACCESS_KEY"),
    })
}

/// Uploads like Egress would (the store itself never writes).
async fn put(cfg: &S3Config, key: &str, body: Vec<u8>) {
    let bucket = Bucket::new(
        cfg.endpoint.parse().unwrap(),
        UrlStyle::Path,
        cfg.bucket.clone(),
        cfg.region.clone(),
    )
    .unwrap();
    let creds = Credentials::new(cfg.access_key_id.clone(), cfg.secret_access_key.clone());
    let url = bucket.put_object(Some(&creds), key).sign(Duration::from_secs(60));
    let res = reqwest::Client::new()
        .put(url.as_str())
        .header("content-type", "video/mp4")
        .body(body)
        .send()
        .await
        .unwrap();
    assert!(res.status().is_success(), "PUT {}", res.status());
}

#[tokio::test]
async fn store_works_against_a_real_s3_server() {
    let Some(cfg) = s3_config() else { return };
    let store = S3Store::from_config(&cfg).unwrap().expect("configured");
    store.check_bucket().await.expect("bucket reachable with this key");

    let key = format!("recordings/test/{}/clip.mp4", uuid::Uuid::new_v4());
    assert_eq!(store.head(&key).await.unwrap(), None, "absent before upload");
    let body: Vec<u8> = (0..10_000u32).map(|i| (i % 251) as u8).collect();
    put(&cfg, &key, body.clone()).await;
    assert_eq!(store.head(&key).await.unwrap(), Some(body.len() as u64));

    let http = reqwest::Client::new();

    // Play link: whole file, and a range (seeking).
    let link = store.presign_get(&key, Duration::from_secs(120), None);
    let res = http.get(&link).send().await.unwrap();
    assert_eq!(res.status().as_u16(), 200, "{link}");
    assert!(res.headers().get("content-disposition").is_none());
    assert_eq!(res.bytes().await.unwrap().to_vec(), body);
    let res = http.get(&link).header("range", "bytes=100-199").send().await.unwrap();
    assert_eq!(res.status().as_u16(), 206);
    assert_eq!(res.bytes().await.unwrap().to_vec(), body[100..200].to_vec());

    // Download link: the server answers with an attachment.
    let link = store.presign_get(&key, Duration::from_secs(120), Some("afifa-2026-12-13-abcd.mp4"));
    let res = http.get(&link).send().await.unwrap();
    assert_eq!(res.status().as_u16(), 200, "{link}");
    let cd = res.headers().get("content-disposition").unwrap().to_str().unwrap().to_string();
    assert_eq!(cd, "attachment; filename=\"afifa-2026-12-13-abcd.mp4\"");

    // A tampered link is refused.
    let tampered = link.replace("afifa-2026-12-13-abcd", "other-name");
    assert_eq!(http.get(&tampered).send().await.unwrap().status().as_u16(), 403);

    // The signature covers the host: the same link through another host fails.
    let mut url = reqwest::Url::parse(&store.presign_get(&key, Duration::from_secs(120), None)).unwrap();
    let other_host = if url.host_str() == Some("localhost") { "127.0.0.1" } else { "localhost" };
    url.set_host(Some(other_host)).unwrap();
    let res = http.get(url.as_str()).send().await;
    if let Ok(res) = res {
        assert_eq!(res.status().as_u16(), 403, "a link must only work through its own host");
    }

    // Through a public proxy (the Caddy route) nothing can be written.
    if cfg.public_endpoint != cfg.endpoint {
        let url = format!("{}/{}/{key}", cfg.public_endpoint, cfg.bucket);
        let res = http.put(&url).body("x").send().await.unwrap();
        assert_eq!(res.status().as_u16(), 405, "PUT through the public endpoint");
        let res = http.delete(&url).send().await.unwrap();
        assert_eq!(res.status().as_u16(), 405, "DELETE through the public endpoint");
    }

    // Delete, then it is gone; deleting again is fine.
    store.delete(&key).await.unwrap();
    assert_eq!(store.head(&key).await.unwrap(), None);
    store.delete(&key).await.unwrap();

    // A wrong secret is refused by the bucket check.
    let mut bad = cfg.clone();
    bad.secret_access_key = "f".repeat(64);
    let bad_store = S3Store::from_config(&bad).unwrap().unwrap();
    match bad_store.check_bucket().await {
        Err(StoreError::Status(code)) => assert_eq!(code, 403),
        other => panic!("expected 403, got {other:?}"),
    }
}

#[tokio::test]
async fn an_unreachable_server_is_an_error_not_a_hang() {
    let cfg = S3Config {
        endpoint: "http://127.0.0.1:1".into(),
        egress_endpoint: "http://127.0.0.1:1".into(),
        public_endpoint: "http://127.0.0.1:1".into(),
        region: "garage".into(),
        bucket: "afifa-recordings".into(),
        access_key_id: "GK0".into(),
        secret_access_key: "s".into(),
    };
    let store = S3Store::from_config(&cfg).unwrap().unwrap();
    assert!(matches!(store.check_bucket().await, Err(StoreError::Request(_))));
    assert!(matches!(store.head("k").await, Err(StoreError::Request(_))));
}
