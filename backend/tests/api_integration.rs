use std::sync::Arc;

use axum::{
    body::Body,
    http::{header, Request, StatusCode},
    Router,
};
use chrono::{Duration, Utc};
use diformat_dashboard::{
    build_app,
    config::{Config, StorageKind},
    db::init_db,
    storage::{LocalStorage, StorageClient},
    AppState,
};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use tower::ServiceExt;

/// Minimal valid 1x1 PNG bytes.
fn tiny_png() -> Vec<u8> {
    vec![
        0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, // PNG signature
        0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52, // IHDR length + type
        0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, // 1x1
        0x08, 0x06, 0x00, 0x00, 0x00, 0x1F, 0x15, 0xC4, 0x89, // RGBA + CRC
        0x00, 0x00, 0x00, 0x0A, 0x49, 0x44, 0x41, 0x54, // IDAT
        0x78, 0x9C, 0x63, 0x00, 0x01, 0x00, 0x00, 0x05, 0x00, 0x01, 0x0D, 0x0A, 0x2D, 0xB4, 0x00,
        0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82, // IEND
    ]
}

/// Minimal valid JPEG header carrying 2x3 SOF0 dimensions.
fn tiny_jpeg() -> Vec<u8> {
    vec![
        0xFF, 0xD8, // SOI
        0xFF, 0xE0, 0x00, 0x10, b'J', b'F', b'I', b'F', 0x00, 0x01, 0x01, 0x00, 0x00, 0x01, 0x00,
        0x01, 0x00, 0x00, // APP0
        0xFF, 0xC0, 0x00, 0x0B, 0x08, 0x00, 0x03, 0x00, 0x02, 0x01, 0x01, 0x11,
        0x00, // SOF0 2x3
        0xFF, 0xD9, // EOI
    ]
}

/// Minimal valid WebP VP8X header with 4x5 dimensions.
fn tiny_webp() -> Vec<u8> {
    // Canvas size stored as (value - 1) in 24-bit little-endian: width=4 -> 3, height=5 -> 4
    let mut buf = vec![
        b'R', b'I', b'F', b'F', 22, 0, 0, 0, // file size - 8 = 22
        b'W', b'E', b'B', b'P', b'V', b'P', b'8', b'X', // chunk
        10, 0, 0, 0, // chunk size = 10
        0, 0, 0, 0, // flags
        3, 0, 0, // width - 1 = 3 => 4px
        4, 0, 0, // height - 1 = 4 => 5px
    ];
    let total_minus_8 = (buf.len() - 8) as u32;
    buf[4..8].copy_from_slice(&total_minus_8.to_le_bytes());
    buf
}

fn build_multipart(
    boundary: &str,
    fields: &[(&str, &str)],
    files: &[(&str, &str, &str, Vec<u8>)],
) -> Vec<u8> {
    let mut body = Vec::new();
    for (name, value) in fields {
        body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
        body.extend_from_slice(
            format!("Content-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n")
                .as_bytes(),
        );
    }
    for (name, filename, content_type, data) in files {
        body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
        body.extend_from_slice(
            format!(
                "Content-Disposition: form-data; name=\"{name}\"; filename=\"{filename}\"\r\n\
                 Content-Type: {content_type}\r\n\r\n"
            )
            .as_bytes(),
        );
        body.extend_from_slice(data);
        body.extend_from_slice(b"\r\n");
    }
    body.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());
    body
}

async fn setup_test_app() -> (Router, AppState, tempfile::TempDir) {
    let tmp = tempfile::tempdir().unwrap();
    let db_path = tmp.path().join("test.db");
    let uploads_dir = tmp.path().join("uploads");

    let config = Arc::new(Config {
        host: "127.0.0.1".to_string(),
        port: 8080,
        database_url: format!("sqlite://{}", db_path.display()),
        jwt_secret: "test-secret-that-is-longer-than-32-bytes-12345".to_string(),
        jwt_ttl_hours: 24,
        admin_username: "admin".to_string(),
        admin_password: Some("supersecret123".to_string()),
        cors_allowed_origins: vec!["http://localhost:5173".to_string()],
        storage_kind: StorageKind::Local,
        local_storage_dir: uploads_dir.to_string_lossy().to_string(),
        public_media_base_url: "http://localhost:8080/media".to_string(),
        r2: None,
        max_slide_bytes: 1024 * 1024,
        max_slides_per_carousel: 5,
        max_body_bytes: 10 * 1024 * 1024,
        claim_lease_seconds: 900,
        llm_base_url: None,
        llm_api_key: None,
        llm_model: "gpt-4o-mini".to_string(),
        public_intake_rate_limit_per_hour: 20,
        meta_instagram: Default::default(),
        rate_limits: Default::default(),
        marketing_schedule: Default::default(),
        telegram: Default::default(),
    });

    let pool = init_db(&config).await.unwrap();
    let storage = StorageClient::Local(
        LocalStorage::new(&uploads_dir, config.public_media_base_url.clone())
            .await
            .unwrap(),
    );
    let state = AppState {
        pool,
        storage,
        config,
        intake_rate_limiter: Default::default(),
    };
    let app = build_app(state.clone());
    (app, state, tmp)
}

async fn json_body(resp: axum::response::Response) -> Value {
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    serde_json::from_slice(&bytes).unwrap()
}

async fn login_admin(app: &Router, password: &str) -> String {
    let req = Request::builder()
        .method("POST")
        .uri("/api/v1/auth/login")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            json!({ "username": "admin", "password": password }).to_string(),
        ))
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let body = json_body(resp).await;
    body["token"].as_str().unwrap().to_string()
}

#[tokio::test]
async fn test_auth_api_keys_and_scopes() {
    let (app, _state, _tmp) = setup_test_app().await;

    // Wrong password rejected
    let bad_req = Request::builder()
        .method("POST")
        .uri("/api/v1/auth/login")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            json!({ "username": "admin", "password": "wrong" }).to_string(),
        ))
        .unwrap();
    assert_eq!(
        app.clone().oneshot(bad_req).await.unwrap().status(),
        StatusCode::UNAUTHORIZED
    );

    let admin_jwt = login_admin(&app, "supersecret123").await;

    // Create read-only API key
    let create_req = Request::builder()
        .method("POST")
        .uri("/api/v1/api-keys")
        .header(header::AUTHORIZATION, format!("Bearer {admin_jwt}"))
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            json!({ "name": "reader-agent", "scopes": ["carousels:read"] }).to_string(),
        ))
        .unwrap();
    let resp = app.clone().oneshot(create_req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::CREATED);
    let body = json_body(resp).await;
    let raw_key = body["raw_key"].as_str().unwrap().to_string();
    let key_id = body["api_key"]["id"].as_str().unwrap().to_string();
    assert!(raw_key.starts_with("dfmt_live_"));

    // Reader key can list carousels
    let list_req = Request::builder()
        .method("GET")
        .uri("/api/v1/carousels")
        .header(header::AUTHORIZATION, format!("Bearer {raw_key}"))
        .body(Body::empty())
        .unwrap();
    assert_eq!(
        app.clone().oneshot(list_req).await.unwrap().status(),
        StatusCode::OK
    );

    // Reader key cannot create carousels or manage API keys
    let write_req = Request::builder()
        .method("POST")
        .uri("/api/v1/carousels")
        .header(header::AUTHORIZATION, format!("Bearer {raw_key}"))
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(json!({ "title": "Nope" }).to_string()))
        .unwrap();
    assert_eq!(
        app.clone().oneshot(write_req).await.unwrap().status(),
        StatusCode::FORBIDDEN
    );

    let keys_req = Request::builder()
        .method("GET")
        .uri("/api/v1/api-keys")
        .header(header::AUTHORIZATION, format!("Bearer {raw_key}"))
        .body(Body::empty())
        .unwrap();
    assert_eq!(
        app.clone().oneshot(keys_req).await.unwrap().status(),
        StatusCode::FORBIDDEN
    );

    // Revoke key -> subsequent calls return 401
    let revoke_req = Request::builder()
        .method("DELETE")
        .uri(format!("/api/v1/api-keys/{key_id}"))
        .header(header::AUTHORIZATION, format!("Bearer {admin_jwt}"))
        .body(Body::empty())
        .unwrap();
    assert_eq!(
        app.clone().oneshot(revoke_req).await.unwrap().status(),
        StatusCode::NO_CONTENT
    );

    let after_revoke = Request::builder()
        .method("GET")
        .uri("/api/v1/carousels")
        .header(header::AUTHORIZATION, format!("Bearer {raw_key}"))
        .body(Body::empty())
        .unwrap();
    assert_eq!(
        app.clone().oneshot(after_revoke).await.unwrap().status(),
        StatusCode::UNAUTHORIZED
    );

    // Admin password change works
    let chg_req = Request::builder()
        .method("POST")
        .uri("/api/v1/auth/change-password")
        .header(header::AUTHORIZATION, format!("Bearer {admin_jwt}"))
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            json!({ "current_password": "supersecret123", "new_password": "newstrongpassword456" })
                .to_string(),
        ))
        .unwrap();
    assert_eq!(
        app.clone().oneshot(chg_req).await.unwrap().status(),
        StatusCode::OK
    );
    let _new_jwt = login_admin(&app, "newstrongpassword456").await;
}

#[tokio::test]
async fn test_multipart_upload_idempotency_reorder_and_delete() {
    let (app, _state, tmp) = setup_test_app().await;
    let admin_jwt = login_admin(&app, "supersecret123").await;
    let uploads_dir = tmp.path().join("uploads");

    let boundary = "TESTBOUNDARY123";
    let png = tiny_png();
    let jpg = tiny_jpeg();
    let webp = tiny_webp();

    // Invalid file bytes rejected with 400
    let bad_mp = build_multipart(
        boundary,
        &[("title", "Bad file")],
        &[("slides", "evil.png", "image/png", b"not-an-image".to_vec())],
    );
    let bad_req = Request::builder()
        .method("POST")
        .uri("/api/v1/carousels")
        .header(header::AUTHORIZATION, format!("Bearer {admin_jwt}"))
        .header(
            header::CONTENT_TYPE,
            format!("multipart/form-data; boundary={boundary}"),
        )
        .body(Body::from(bad_mp))
        .unwrap();
    assert_eq!(
        app.clone().oneshot(bad_req).await.unwrap().status(),
        StatusCode::BAD_REQUEST
    );

    // Valid one-shot multipart upload with PNG + JPEG + WebP
    let mp = build_multipart(
        boundary,
        &[
            ("external_id", "agent-run-001"),
            ("title", "5 Tips Format Skripsi"),
            ("caption", "Biar nggak revisi berulang."),
            ("hashtags", "[\"#skripsi\",\"#diformat\"]"),
            ("category", "edukasi"),
            ("tags", "tips,mahasiswa"),
            ("aspect_ratio", "4:5"),
            ("status", "draft"),
        ],
        &[
            ("slides", "cover.png", "image/png", png.clone()),
            ("slides", "step1.jpg", "image/jpeg", jpg),
            ("slides", "step2.webp", "image/webp", webp),
        ],
    );

    let create_req = Request::builder()
        .method("POST")
        .uri("/api/v1/carousels")
        .header(header::AUTHORIZATION, format!("Bearer {admin_jwt}"))
        .header(
            header::CONTENT_TYPE,
            format!("multipart/form-data; boundary={boundary}"),
        )
        .body(Body::from(mp.clone()))
        .unwrap();
    let resp = app.clone().oneshot(create_req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::CREATED);
    let created = json_body(resp).await;

    let carousel_id = created["id"].as_str().unwrap().to_string();
    let slides = created["slides"].as_array().unwrap();
    assert_eq!(slides.len(), 3);
    assert_eq!(slides[0]["mime_type"], "image/png");
    assert_eq!(slides[0]["width"], 1);
    assert_eq!(slides[0]["height"], 1);
    assert_eq!(slides[1]["mime_type"], "image/jpeg");
    assert_eq!(slides[1]["width"], 2);
    assert_eq!(slides[1]["height"], 3);
    assert_eq!(slides[2]["mime_type"], "image/webp");
    assert_eq!(slides[2]["width"], 4);
    assert_eq!(slides[2]["height"], 5);

    let s0_key = slides[0]["storage_key"].as_str().unwrap().to_string();
    let s1_key = slides[1]["storage_key"].as_str().unwrap().to_string();
    let s2_key = slides[2]["storage_key"].as_str().unwrap().to_string();

    // Serve local media returns exact PNG bytes
    let media_req = Request::builder()
        .method("GET")
        .uri(format!("/media/{s0_key}"))
        .body(Body::empty())
        .unwrap();
    let media_resp = app.clone().oneshot(media_req).await.unwrap();
    assert_eq!(media_resp.status(), StatusCode::OK);
    let served = media_resp.into_body().collect().await.unwrap().to_bytes();
    assert_eq!(&served[..], &png[..]);

    // Idempotent replay with same external_id returns 200 + header without duplicating
    let replay_req = Request::builder()
        .method("POST")
        .uri("/api/v1/carousels")
        .header(header::AUTHORIZATION, format!("Bearer {admin_jwt}"))
        .header(
            header::CONTENT_TYPE,
            format!("multipart/form-data; boundary={boundary}"),
        )
        .body(Body::from(mp))
        .unwrap();
    let replay_resp = app.clone().oneshot(replay_req).await.unwrap();
    assert_eq!(replay_resp.status(), StatusCode::OK);
    assert_eq!(
        replay_resp
            .headers()
            .get("x-idempotent-replay")
            .unwrap()
            .to_str()
            .unwrap(),
        "true"
    );
    let replay_body = json_body(replay_resp).await;
    assert_eq!(replay_body["id"], carousel_id);

    // Reorder slides (reverse)
    let s0_id = slides[0]["id"].as_str().unwrap().to_string();
    let s1_id = slides[1]["id"].as_str().unwrap().to_string();
    let s2_id = slides[2]["id"].as_str().unwrap().to_string();

    let reorder_req = Request::builder()
        .method("PUT")
        .uri(format!("/api/v1/carousels/{carousel_id}/slides/reorder"))
        .header(header::AUTHORIZATION, format!("Bearer {admin_jwt}"))
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            json!({ "slide_ids": [s2_id, s0_id, s1_id] }).to_string(),
        ))
        .unwrap();
    let reorder_resp = app.clone().oneshot(reorder_req).await.unwrap();
    assert_eq!(reorder_resp.status(), StatusCode::OK);
    let reordered = json_body(reorder_resp).await;
    assert_eq!(reordered["slides"][0]["id"], s2_id);
    assert_eq!(reordered["slides"][1]["id"], s0_id);
    assert_eq!(reordered["slides"][2]["id"], s1_id);

    // Update slide alt_text
    let alt_req = Request::builder()
        .method("PATCH")
        .uri(format!("/api/v1/carousels/{carousel_id}/slides/{s0_id}"))
        .header(header::AUTHORIZATION, format!("Bearer {admin_jwt}"))
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            json!({ "alt_text": "Cover tips skripsi" }).to_string(),
        ))
        .unwrap();
    let alt_resp = app.clone().oneshot(alt_req).await.unwrap();
    assert_eq!(alt_resp.status(), StatusCode::OK);
    let alt_body = json_body(alt_resp).await;
    assert_eq!(alt_body["slides"][1]["alt_text"], "Cover tips skripsi");

    // Delete one slide -> file deleted from disk & positions compacted
    let del_slide_req = Request::builder()
        .method("DELETE")
        .uri(format!("/api/v1/carousels/{carousel_id}/slides/{s1_id}"))
        .header(header::AUTHORIZATION, format!("Bearer {admin_jwt}"))
        .body(Body::empty())
        .unwrap();
    let del_slide_resp = app.clone().oneshot(del_slide_req).await.unwrap();
    assert_eq!(del_slide_resp.status(), StatusCode::OK);
    assert!(!uploads_dir.join(&s1_key).exists());
    assert!(uploads_dir.join(&s0_key).exists());
    assert!(uploads_dir.join(&s2_key).exists());

    // Archive preserves files on disk
    let archive_req = Request::builder()
        .method("PATCH")
        .uri(format!("/api/v1/carousels/{carousel_id}"))
        .header(header::AUTHORIZATION, format!("Bearer {admin_jwt}"))
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(json!({ "status": "archived" }).to_string()))
        .unwrap();
    assert_eq!(
        app.clone().oneshot(archive_req).await.unwrap().status(),
        StatusCode::OK
    );
    assert!(uploads_dir.join(&s0_key).exists());

    // Hard DELETE removes all remaining files from disk
    let del_req = Request::builder()
        .method("DELETE")
        .uri(format!("/api/v1/carousels/{carousel_id}"))
        .header(header::AUTHORIZATION, format!("Bearer {admin_jwt}"))
        .body(Body::empty())
        .unwrap();
    assert_eq!(
        app.clone().oneshot(del_req).await.unwrap().status(),
        StatusCode::NO_CONTENT
    );
    assert!(!uploads_dir.join(&s0_key).exists());
    assert!(!uploads_dir.join(&s2_key).exists());
}

#[tokio::test]
async fn test_publishing_claim_lease_expiry_and_openapi() {
    let (app, state, _tmp) = setup_test_app().await;
    let admin_jwt = login_admin(&app, "supersecret123").await;

    // Create publish-scoped API key
    let key_req = Request::builder()
        .method("POST")
        .uri("/api/v1/api-keys")
        .header(header::AUTHORIZATION, format!("Bearer {admin_jwt}"))
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            json!({ "name": "ig-publisher", "scopes": ["carousels:read", "carousels:publish"] })
                .to_string(),
        ))
        .unwrap();
    let pub_key = json_body(app.clone().oneshot(key_req).await.unwrap()).await["raw_key"]
        .as_str()
        .unwrap()
        .to_string();

    // Create a ready carousel due now, and another scheduled in the future
    let future_ts = (Utc::now() + Duration::days(3)).to_rfc3339();
    let c1_req = Request::builder()
        .method("POST")
        .uri("/api/v1/carousels")
        .header(header::AUTHORIZATION, format!("Bearer {admin_jwt}"))
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            json!({ "title": "Due Ready", "status": "ready" }).to_string(),
        ))
        .unwrap();
    let c1_id = json_body(app.clone().oneshot(c1_req).await.unwrap()).await["id"]
        .as_str()
        .unwrap()
        .to_string();

    let c2_req = Request::builder()
        .method("POST")
        .uri("/api/v1/carousels")
        .header(header::AUTHORIZATION, format!("Bearer {admin_jwt}"))
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            json!({ "title": "Future Ready", "status": "ready", "scheduled_at": future_ts })
                .to_string(),
        ))
        .unwrap();
    let _c2_id = json_body(app.clone().oneshot(c2_req).await.unwrap()).await["id"]
        .as_str()
        .unwrap()
        .to_string();

    // claim-next picks Due Ready
    let claim_req = Request::builder()
        .method("POST")
        .uri("/api/v1/carousels/claim-next")
        .header(header::AUTHORIZATION, format!("Bearer {pub_key}"))
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(json!({ "only_due": true }).to_string()))
        .unwrap();
    let claim_resp = app.clone().oneshot(claim_req).await.unwrap();
    assert_eq!(claim_resp.status(), StatusCode::OK);
    let claimed = json_body(claim_resp).await;
    assert_eq!(claimed["id"], c1_id);
    assert_eq!(claimed["status"], "publishing");

    // Second claim-next finds nothing due -> 204
    let claim_empty = Request::builder()
        .method("POST")
        .uri("/api/v1/carousels/claim-next")
        .header(header::AUTHORIZATION, format!("Bearer {pub_key}"))
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(json!({ "only_due": true }).to_string()))
        .unwrap();
    assert_eq!(
        app.clone().oneshot(claim_empty).await.unwrap().status(),
        StatusCode::NO_CONTENT
    );

    // Direct claim on already-locked carousel -> 409 Conflict
    let conflict_req = Request::builder()
        .method("POST")
        .uri(format!("/api/v1/carousels/{c1_id}/claim"))
        .header(header::AUTHORIZATION, format!("Bearer {pub_key}"))
        .body(Body::empty())
        .unwrap();
    assert_eq!(
        app.clone().oneshot(conflict_req).await.unwrap().status(),
        StatusCode::CONFLICT
    );

    // Simulate expired lease -> can be reclaimed automatically
    let expired = (Utc::now() - Duration::minutes(5)).to_rfc3339();
    sqlx::query("UPDATE carousels SET locked_until = ? WHERE id = ?")
        .bind(&expired)
        .bind(&c1_id)
        .execute(&state.pool)
        .await
        .unwrap();

    let reclaim_req = Request::builder()
        .method("POST")
        .uri(format!("/api/v1/carousels/{c1_id}/claim"))
        .header(header::AUTHORIZATION, format!("Bearer {pub_key}"))
        .body(Body::empty())
        .unwrap();
    assert_eq!(
        app.clone().oneshot(reclaim_req).await.unwrap().status(),
        StatusCode::OK
    );

    // Report failed -> publisher cannot force-unlock (admin only)
    let fail_req = Request::builder()
        .method("POST")
        .uri(format!("/api/v1/carousels/{c1_id}/failed"))
        .header(header::AUTHORIZATION, format!("Bearer {pub_key}"))
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            json!({ "error": "IG API rate limit" }).to_string(),
        ))
        .unwrap();
    assert_eq!(
        app.clone().oneshot(fail_req).await.unwrap().status(),
        StatusCode::OK
    );

    let agent_unlock = Request::builder()
        .method("POST")
        .uri(format!("/api/v1/carousels/{c1_id}/unlock"))
        .header(header::AUTHORIZATION, format!("Bearer {pub_key}"))
        .body(Body::empty())
        .unwrap();
    assert_eq!(
        app.clone().oneshot(agent_unlock).await.unwrap().status(),
        StatusCode::FORBIDDEN
    );

    // Admin unlocks -> back to ready, then report published
    let admin_unlock = Request::builder()
        .method("POST")
        .uri(format!("/api/v1/carousels/{c1_id}/unlock"))
        .header(header::AUTHORIZATION, format!("Bearer {admin_jwt}"))
        .body(Body::empty())
        .unwrap();
    assert_eq!(
        app.clone().oneshot(admin_unlock).await.unwrap().status(),
        StatusCode::OK
    );

    let pub_req = Request::builder()
        .method("POST")
        .uri(format!("/api/v1/carousels/{c1_id}/published"))
        .header(header::AUTHORIZATION, format!("Bearer {pub_key}"))
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            json!({
                "ig_post_id": "17999999999",
                "ig_permalink": "https://instagram.com/p/diformat123/"
            })
            .to_string(),
        ))
        .unwrap();
    let pub_resp = app.clone().oneshot(pub_req).await.unwrap();
    assert_eq!(pub_resp.status(), StatusCode::OK);
    let published = json_body(pub_resp).await;
    assert_eq!(published["status"], "published");
    assert_eq!(published["ig_post_id"], "17999999999");
    assert!(published["activities"].as_array().unwrap().len() >= 5);

    // OpenAPI JSON and Scalar docs return 200
    let openapi_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/openapi.json")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(openapi_resp.status(), StatusCode::OK);
    let spec = json_body(openapi_resp).await;
    assert!(spec["paths"]["/api/v1/carousels"].is_object());

    let docs_resp = app
        .clone()
        .oneshot(Request::builder().uri("/docs").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(docs_resp.status(), StatusCode::OK);
}

#[tokio::test]
async fn test_admin_login_rate_limiting_returns_429() {
    let (app, state, _tmp) = setup_test_app().await;
    let max_attempts = state.config.rate_limits.admin_login_max_attempts;

    for _ in 0..max_attempts {
        let req = Request::builder()
            .method("POST")
            .uri("/api/v1/auth/login")
            .header(header::CONTENT_TYPE, "application/json")
            .header("x-forwarded-for", "203.0.113.10")
            .body(Body::from(
                json!({ "username": "admin", "password": "wrong-password" }).to_string(),
            ))
            .unwrap();
        let resp = app.clone().oneshot(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);
    }

    // Exceeding the limit from the same IP returns 429 Too Many Requests + Retry-After header
    let blocked_req = Request::builder()
        .method("POST")
        .uri("/api/v1/auth/login")
        .header(header::CONTENT_TYPE, "application/json")
        .header("x-forwarded-for", "203.0.113.10")
        .body(Body::from(
            json!({ "username": "admin", "password": "supersecret123" }).to_string(),
        ))
        .unwrap();
    let blocked_resp = app.clone().oneshot(blocked_req).await.unwrap();
    assert_eq!(blocked_resp.status(), StatusCode::TOO_MANY_REQUESTS);
    let retry_after: u64 = blocked_resp
        .headers()
        .get(header::RETRY_AFTER)
        .expect("missing Retry-After header")
        .to_str()
        .unwrap()
        .parse()
        .unwrap();
    assert!(retry_after > 0);
    let body = json_body(blocked_resp).await;
    assert_eq!(body["error"]["code"], "too_many_requests");

    // Different IP is still allowed to authenticate normally
    let other_ip_req = Request::builder()
        .method("POST")
        .uri("/api/v1/auth/login")
        .header(header::CONTENT_TYPE, "application/json")
        .header("x-forwarded-for", "203.0.113.11")
        .body(Body::from(
            json!({ "username": "admin", "password": "supersecret123" }).to_string(),
        ))
        .unwrap();
    let other_ip_resp = app.clone().oneshot(other_ip_req).await.unwrap();
    assert_eq!(other_ip_resp.status(), StatusCode::OK);
}
