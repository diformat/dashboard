use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

use axum::{
    body::Body,
    extract::{Path, Query, State},
    http::{header, Request, StatusCode},
    routing::{get, post},
    Json, Router,
};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use diformat_dashboard::{
    build_app,
    config::{Config, MetaInstagramConfig, StorageKind},
    db::init_db,
    storage::{LocalStorage, StorageClient},
    AppState,
};
use hmac::{Hmac, Mac};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use sha2::Sha256;
use tokio::net::TcpListener;
use tower::ServiceExt;
use url::Url;

type HmacSha256 = Hmac<Sha256>;

fn tiny_png() -> Vec<u8> {
    vec![
        0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44,
        0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F,
        0x15, 0xC4, 0x89, 0x00, 0x00, 0x00, 0x0A, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0x00,
        0x01, 0x00, 0x00, 0x05, 0x00, 0x01, 0x0D, 0x0A, 0x2D, 0xB4, 0x00, 0x00, 0x00, 0x00, 0x49,
        0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
    ]
}

fn tiny_jpeg() -> Vec<u8> {
    vec![
        0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10, b'J', b'F', b'I', b'F', 0x00, 0x01, 0x01, 0x00, 0x00,
        0x01, 0x00, 0x01, 0x00, 0x00, 0xFF, 0xC0, 0x00, 0x0B, 0x08, 0x00, 0x05, 0x00, 0x04, 0x01,
        0x01, 0x11, 0x00, 0xFF, 0xD9,
    ]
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

#[derive(Default)]
struct MockMetaState {
    poll_counts: HashMap<String, usize>,
    next_container_idx: usize,
    force_token_invalid: bool,
    simulate_publish_500_then_published: bool,
    last_media_payloads: Vec<Value>,
}

async fn spawn_mock_meta_server() -> (String, Arc<Mutex<MockMetaState>>) {
    let state = Arc::new(Mutex::new(MockMetaState::default()));

    let app = Router::new()
        .route(
            "/v27.0/oauth/access_token",
            get(|Query(q): Query<HashMap<String, String>>| async move {
                assert_eq!(q.get("client_id").map(String::as_str), Some("meta_app_123"));
                assert_eq!(
                    q.get("client_secret").map(String::as_str),
                    Some("meta_secret_xyz")
                );
                assert_eq!(q.get("code").map(String::as_str), Some("valid_code_1"));
                Json(json!({
                    "access_token": "SUAT_SECRET_PLAINTEXT_TOKEN_999",
                    "token_type": "bearer"
                }))
            }),
        )
        .route(
            "/v27.0/me",
            get(|State(st): State<Arc<Mutex<MockMetaState>>>| async move {
                if st.lock().unwrap().force_token_invalid {
                    return (
                        StatusCode::UNAUTHORIZED,
                        Json(json!({ "error": { "code": 190, "message": "Token revoked" } })),
                    );
                }
                (
                    StatusCode::OK,
                    Json(json!({
                        "id": "sys_user_42",
                        "client_business_id": "biz_777"
                    })),
                )
            }),
        )
        .route(
            "/v27.0/me/permissions",
            get(|| async {
                Json(json!({
                    "data": [
                        { "permission": "instagram_basic", "status": "granted" },
                        { "permission": "instagram_content_publish", "status": "granted" },
                        { "permission": "instagram_manage_insights", "status": "declined" }
                    ]
                }))
            }),
        )
        .route(
            "/v27.0/me/assigned_instagram_accounts",
            get(|Query(q): Query<HashMap<String, String>>| async move {
                if q.get("after").map(String::as_str) == Some("cursor_page_2") {
                    Json(json!({
                        "data": [
                            { "id": "ig_2002", "username": "diformat_backup" }
                        ]
                    }))
                } else {
                    Json(json!({
                        "data": [
                            { "id": "ig_1001", "username": "diformat.id" }
                        ],
                        "paging": {
                            "cursors": { "after": "cursor_page_2" }
                        }
                    }))
                }
            }),
        )
        .route(
            "/v27.0/{id}",
            get(
                |State(st): State<Arc<Mutex<MockMetaState>>>,
                 Path(id): Path<String>,
                 Query(q): Query<HashMap<String, String>>| async move {
                    let mut guard = st.lock().unwrap();
                    if guard.force_token_invalid {
                        return (
                            StatusCode::UNAUTHORIZED,
                            Json(json!({ "error": { "code": 190, "message": "Invalid OAuth access token" } })),
                        );
                    }
                    let fields = q.get("fields").map(String::as_str).unwrap_or("");
                    if fields.contains("status_code") {
                        let count = {
                            let entry = guard.poll_counts.entry(id.clone()).or_insert(0);
                            *entry += 1;
                            *entry
                        };
                        let code = if guard.simulate_publish_500_then_published && count >= 3 {
                            "PUBLISHED"
                        } else if count == 1 {
                            "IN_PROGRESS"
                        } else {
                            "FINISHED"
                        };
                        return (
                            StatusCode::OK,
                            Json(json!({ "id": id, "status_code": code })),
                        );
                    }
                    if fields.contains("permalink") {
                        return (
                            StatusCode::OK,
                            Json(json!({
                                "id": id,
                                "permalink": format!("https://www.instagram.com/p/{id}/")
                            })),
                        );
                    }
                    if id == "ig_1001" {
                        (
                            StatusCode::OK,
                            Json(json!({
                                "id": "ig_1001",
                                "username": "diformat.id",
                                "name": "diformat.id Official",
                                "followers_count": 12450,
                                "media_count": 88
                            })),
                        )
                    } else {
                        (
                            StatusCode::OK,
                            Json(json!({
                                "id": id,
                                "username": "diformat_backup",
                                "name": "diformat Backup",
                                "followers_count": 320,
                                "media_count": 12
                            })),
                        )
                    }
                },
            ),
        )
        .route(
            "/v27.0/{id}/content_publishing_limit",
            get(|| async {
                Json(json!({
                    "data": [{
                        "quota_usage": 4,
                        "config": { "quota_total": 50, "quota_duration": 86400 }
                    }]
                }))
            }),
        )
        .route(
            "/v27.0/{id}/subscribed_apps",
            get(|| async {
                Json(json!({
                    "data": [{
                        "id": "meta_app_123",
                        "subscribed_fields": ["comments", "messages"]
                    }]
                }))
            })
            .post(|| async { Json(json!({ "success": true })) }),
        )
        .route(
            "/v27.0/{id}/media",
            get(|State(st): State<Arc<Mutex<MockMetaState>>>| async move {
                let guard = st.lock().unwrap();
                if guard.simulate_publish_500_then_published {
                    return (
                        StatusCode::OK,
                        Json(json!({
                            "data": [{
                                "id": "recovered_media_9001",
                                "media_type": "CAROUSEL_ALBUM",
                                "caption": "Recovered Carousel Caption",
                                "permalink": "https://www.instagram.com/p/recovered_media_9001/",
                                "timestamp": chrono::Utc::now().to_rfc3339()
                            }]
                        })),
                    );
                }
                (StatusCode::OK, Json(json!({ "data": [] })))
            })
            .post(
                |State(st): State<Arc<Mutex<MockMetaState>>>, Json(payload): Json<Value>| async move {
                    let mut guard = st.lock().unwrap();
                    if guard.force_token_invalid {
                        return (
                            StatusCode::UNAUTHORIZED,
                            Json(json!({ "error": { "code": 190, "message": "Token expired or revoked" } })),
                        );
                    }
                    guard.next_container_idx += 1;
                    let cid = format!("container_{}", guard.next_container_idx);
                    guard.last_media_payloads.push(payload);
                    (StatusCode::OK, Json(json!({ "id": cid })))
                },
            ),
        )
        .route(
            "/v27.0/{id}/media_publish",
            post(
                |State(st): State<Arc<Mutex<MockMetaState>>>, Json(payload): Json<Value>| async move {
                    if st.lock().unwrap().simulate_publish_500_then_published {
                        return (
                            StatusCode::INTERNAL_SERVER_ERROR,
                            Json(json!({ "error": { "code": 2, "message": "Temporary upstream timeout" } })),
                        );
                    }
                    let cid = payload
                        .get("creation_id")
                        .and_then(Value::as_str)
                        .unwrap_or("unknown");
                    (
                        StatusCode::OK,
                        Json(json!({ "id": format!("media_{cid}") })),
                    )
                },
            ),
        )
        .with_state(state.clone());

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    (format!("http://{addr}"), state)
}

async fn setup_app(mock_base: &str) -> (Router, AppState, tempfile::TempDir) {
    let tmp = tempfile::tempdir().unwrap();
    let db_path = tmp.path().join("ig_test.db");
    let uploads_dir = tmp.path().join("uploads");

    let config = Arc::new(Config {
        host: "127.0.0.1".to_string(),
        port: 8080,
        database_url: format!("sqlite://{}", db_path.display()),
        jwt_secret: "test-secret-that-is-longer-than-32-bytes-ig-test".to_string(),
        jwt_ttl_hours: 24,
        admin_username: "admin".to_string(),
        admin_password: Some("supersecret123".to_string()),
        cors_allowed_origins: vec!["http://localhost:5173".to_string()],
        storage_kind: StorageKind::Local,
        local_storage_dir: uploads_dir.to_string_lossy().to_string(),
        public_media_base_url: "https://cdn.diformat.id".to_string(),
        r2: None,
        max_slide_bytes: 1024 * 1024,
        max_slides_per_carousel: 20,
        max_body_bytes: 10 * 1024 * 1024,
        claim_lease_seconds: 900,
        llm_base_url: None,
        llm_api_key: None,
        llm_model: "gpt-4o-mini".to_string(),
        public_intake_rate_limit_per_hour: 20,
        meta_instagram: MetaInstagramConfig {
            app_id: Some("meta_app_123".to_string()),
            app_secret: Some("meta_secret_xyz".to_string()),
            unified_login_config_id: Some("cfg_999888".to_string()),
            oauth_redirect_uri: Some(
                "https://api.diformat.id/api/v1/integrations/instagram/oauth/callback".to_string(),
            ),
            graph_version: "v27.0".to_string(),
            graph_base_url: mock_base.to_string(),
            oauth_dialog_base_url: "https://www.facebook.com/dialog/oauth".to_string(),
            webhook_verify_token: Some("verify_token_abc".to_string()),
            frontend_base_url: Some("http://localhost:5173".to_string()),
            token_encryption_key: Some("enc_key_for_ig_tests_32bytes_min".to_string()),
            configured_permissions: vec![
                "instagram_basic".to_string(),
                "instagram_content_publish".to_string(),
            ],
            allow_insecure_media_urls: false,
            container_poll_interval_ms: 5,
            container_poll_max_attempts: 5,
        },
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
    (build_app(state.clone()), state, tmp)
}

async fn login_admin(app: &Router) -> String {
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/auth/login")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({ "username": "admin", "password": "supersecret123" }).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    let val: Value = serde_json::from_slice(&bytes).unwrap();
    val["token"].as_str().unwrap().to_string()
}

fn make_signed_request(secret: &str, user_id: &str) -> String {
    let payload = json!({ "algorithm": "HMAC-SHA256", "user_id": user_id });
    let encoded_payload = URL_SAFE_NO_PAD.encode(serde_json::to_vec(&payload).unwrap());
    let mut mac = HmacSha256::new_from_slice(secret.as_bytes()).unwrap();
    mac.update(encoded_payload.as_bytes());
    let encoded_sig = URL_SAFE_NO_PAD.encode(mac.finalize().into_bytes());
    format!("{encoded_sig}.{encoded_payload}")
}

#[tokio::test]
async fn instagram_unified_login_full_lifecycle_and_webhooks() {
    let (mock_base, mock_state) = spawn_mock_meta_server().await;
    let (app, state, _tmp) = setup_app(&mock_base).await;
    let token = login_admin(&app).await;

    // 1. Start OAuth Unified Login flow (must include config_id & prompt=login, NO scope)
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/integrations/instagram/oauth/start")
                .header(header::AUTHORIZATION, format!("Bearer {token}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({ "return_url": "http://localhost:5173/integrations/instagram" })
                        .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let start_val: Value =
        serde_json::from_slice(&resp.into_body().collect().await.unwrap().to_bytes()).unwrap();
    let auth_url = Url::parse(start_val["authorization_url"].as_str().unwrap()).unwrap();
    let params: HashMap<String, String> = auth_url.query_pairs().into_owned().collect();
    assert_eq!(
        params.get("config_id").map(String::as_str),
        Some("cfg_999888")
    );
    assert_eq!(params.get("prompt").map(String::as_str), Some("login"));
    assert!(!params.contains_key("scope"));
    let oauth_state = start_val["state"].as_str().unwrap().to_string();

    // 2. OAuth Callback: exchanges code, discovers 2 paginated IG accounts, stores encrypted SUAT
    let cb_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri(format!(
                    "/api/v1/integrations/instagram/oauth/callback?code=valid_code_1&state={oauth_state}"
                ))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(cb_resp.status(), StatusCode::TEMPORARY_REDIRECT);
    let location = cb_resp
        .headers()
        .get(header::LOCATION)
        .unwrap()
        .to_str()
        .unwrap();
    assert!(location.contains("ig_status=select_account"));
    assert!(!location.contains("SUAT_SECRET_PLAINTEXT_TOKEN_999"));

    // Verify replayed state is rejected
    let replay_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri(format!(
                    "/api/v1/integrations/instagram/oauth/callback?code=valid_code_1&state={oauth_state}"
                ))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let replay_loc = replay_resp
        .headers()
        .get(header::LOCATION)
        .unwrap()
        .to_str()
        .unwrap();
    assert!(replay_loc.contains("ig_status=error"));

    // Verify token is encrypted at rest in SQLite
    let (enc_tok,): (String,) = sqlx::query_as(
        "SELECT access_token_enc FROM instagram_connections WHERE ig_account_id = 'ig_1001'",
    )
    .fetch_one(&state.pool)
    .await
    .unwrap();
    assert!(enc_tok.starts_with("v1:"));
    assert!(!enc_tok.contains("SUAT_SECRET_PLAINTEXT_TOKEN_999"));

    // 3. Status lists both discovered accounts with observed permissions (excluding declined)
    let st_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/api/v1/integrations/instagram/status?include_quota=false")
                .header(header::AUTHORIZATION, format!("Bearer {token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(st_resp.status(), StatusCode::OK);
    let status_val: Value =
        serde_json::from_slice(&st_resp.into_body().collect().await.unwrap().to_bytes()).unwrap();
    let conns = status_val["connections"].as_array().unwrap();
    assert_eq!(conns.len(), 2);
    let primary_id = conns
        .iter()
        .find(|c| c["ig_account_id"] == "ig_1001")
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    let scopes = conns[0]["granted_scopes"].as_array().unwrap();
    assert_eq!(scopes.len(), 2);
    assert_eq!(conns[0]["permissions_source"], "observed");
    assert!(conns[0].get("access_token_enc").is_none());

    // 4. Select active account + Verify (with quota) + Subscribe webhooks
    let sel_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/integrations/instagram/select-account")
                .header(header::AUTHORIZATION, format!("Bearer {token}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({ "connection_id": primary_id }).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(sel_resp.status(), StatusCode::OK);

    let verify_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!(
                    "/api/v1/integrations/instagram/connections/{primary_id}/verify"
                ))
                .header(header::AUTHORIZATION, format!("Bearer {token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(verify_resp.status(), StatusCode::OK);
    let ver_val: Value =
        serde_json::from_slice(&verify_resp.into_body().collect().await.unwrap().to_bytes())
            .unwrap();
    assert_eq!(ver_val["quota"]["quota_usage"], 4);
    assert_eq!(ver_val["quota"]["remaining"], 46);

    let sub_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!(
                    "/api/v1/integrations/instagram/connections/{primary_id}/subscribe-webhooks"
                ))
                .header(header::AUTHORIZATION, format!("Bearer {token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(sub_resp.status(), StatusCode::OK);
    let sub_val: Value =
        serde_json::from_slice(&sub_resp.into_body().collect().await.unwrap().to_bytes()).unwrap();
    assert_eq!(sub_val["webhook_subscribed"], true);

    // 5. Create carousel with 1 PNG + 1 JPEG -> preflight flags PNG -> raw + replace -> preflight passes -> publish!
    let boundary = "----UnifiedBoundary";
    let mp = build_multipart(
        boundary,
        &[
            ("title", "Carousel Unified Test"),
            ("caption", "Tes publikasi langsung"),
            ("hashtags", r##"["#diformat","#unifiedlogin"]"##),
            ("status", "ready"),
            ("alt_texts", r#"["Slide pertama PNG","Slide kedua JPEG"]"#),
        ],
        &[
            ("slides", "s1.png", "image/png", tiny_png()),
            ("slides", "s2.jpg", "image/jpeg", tiny_jpeg()),
        ],
    );
    let create_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/carousels")
                .header(header::AUTHORIZATION, format!("Bearer {token}"))
                .header(
                    header::CONTENT_TYPE,
                    format!("multipart/form-data; boundary={boundary}"),
                )
                .body(Body::from(mp))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(create_resp.status(), StatusCode::CREATED);
    let created: Value =
        serde_json::from_slice(&create_resp.into_body().collect().await.unwrap().to_bytes())
            .unwrap();
    let carousel_id = created["id"].as_str().unwrap().to_string();
    let slide1_id = created["slides"][0]["id"].as_str().unwrap().to_string();

    // Preflight blocks PNG slide
    let pf_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri(format!(
                    "/api/v1/carousels/{carousel_id}/instagram-preflight"
                ))
                .header(header::AUTHORIZATION, format!("Bearer {token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(pf_resp.status(), StatusCode::OK);
    let pf_val: Value =
        serde_json::from_slice(&pf_resp.into_body().collect().await.unwrap().to_bytes()).unwrap();
    assert_eq!(pf_val["ready_to_publish"], false);
    assert_eq!(pf_val["non_jpeg_slide_ids"].as_array().unwrap().len(), 1);

    // Fetch raw slide bytes
    let raw_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri(format!(
                    "/api/v1/carousels/{carousel_id}/slides/{slide1_id}/raw"
                ))
                .header(header::AUTHORIZATION, format!("Bearer {token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(raw_resp.status(), StatusCode::OK);
    assert_eq!(
        raw_resp.headers().get(header::CONTENT_TYPE).unwrap(),
        "image/png"
    );

    // Replace PNG slide in-place with JPEG (preserving position=0 & alt_text)
    let rep_mp = build_multipart(
        boundary,
        &[],
        &[("file", "s1.jpg", "image/jpeg", tiny_jpeg())],
    );
    let rep_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PUT")
                .uri(format!(
                    "/api/v1/carousels/{carousel_id}/slides/{slide1_id}/file"
                ))
                .header(header::AUTHORIZATION, format!("Bearer {token}"))
                .header(
                    header::CONTENT_TYPE,
                    format!("multipart/form-data; boundary={boundary}"),
                )
                .body(Body::from(rep_mp))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(rep_resp.status(), StatusCode::OK);
    let rep_val: Value =
        serde_json::from_slice(&rep_resp.into_body().collect().await.unwrap().to_bytes()).unwrap();
    assert_eq!(rep_val["slides"][0]["id"], slide1_id);
    assert_eq!(rep_val["slides"][0]["mime_type"], "image/jpeg");
    assert_eq!(rep_val["slides"][0]["alt_text"], "Slide pertama PNG");

    // Publish multi-slide Carousel via Unified Login
    let pub_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/v1/carousels/{carousel_id}/publish-now"))
                .header(header::AUTHORIZATION, format!("Bearer {token}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(json!({ "check_quota": true }).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(pub_resp.status(), StatusCode::OK);
    let pub_val: Value =
        serde_json::from_slice(&pub_resp.into_body().collect().await.unwrap().to_bytes()).unwrap();
    assert_eq!(pub_val["status"], "published");
    assert_eq!(pub_val["ig_post_id"], "media_container_3");
    assert_eq!(
        pub_val["ig_permalink"],
        "https://www.instagram.com/p/media_container_3/"
    );
    {
        let payloads = mock_state.lock().unwrap().last_media_payloads.clone();
        assert_eq!(payloads.len(), 3);
        assert_eq!(payloads[0]["is_carousel_item"], true);
        assert_eq!(payloads[0]["alt_text"], "Slide pertama PNG");
        assert_eq!(payloads[2]["media_type"], "CAROUSEL");
        assert_eq!(payloads[2]["children"], "container_1,container_2");
    }

    // 6. Single-image publish with revoked token (code 190) transitions connection to reconnect_required
    let single_mp = build_multipart(
        boundary,
        &[
            ("title", "Single Slide Test"),
            ("caption", "Halo"),
            ("status", "ready"),
        ],
        &[("slides", "single.jpg", "image/jpeg", tiny_jpeg())],
    );
    let s_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/carousels")
                .header(header::AUTHORIZATION, format!("Bearer {token}"))
                .header(
                    header::CONTENT_TYPE,
                    format!("multipart/form-data; boundary={boundary}"),
                )
                .body(Body::from(single_mp))
                .unwrap(),
        )
        .await
        .unwrap();
    let single_val: Value =
        serde_json::from_slice(&s_resp.into_body().collect().await.unwrap().to_bytes()).unwrap();
    let single_id = single_val["id"].as_str().unwrap().to_string();

    mock_state.lock().unwrap().force_token_invalid = true;
    let fail_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/v1/carousels/{single_id}/publish-now"))
                .header(header::AUTHORIZATION, format!("Bearer {token}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(json!({ "check_quota": false }).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(fail_resp.status(), StatusCode::CONFLICT);
    let (conn_status,): (String,) =
        sqlx::query_as("SELECT status FROM instagram_connections WHERE id = ?")
            .bind(&primary_id)
            .fetch_one(&state.pool)
            .await
            .unwrap();
    assert_eq!(conn_status, "reconnect_required");

    // 7. Meta Webhooks verification + HMAC-SHA256 validation
    let wh_get = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/api/v1/webhooks/meta?hub.mode=subscribe&hub.verify_token=verify_token_abc&hub.challenge=12345")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(wh_get.status(), StatusCode::OK);
    let challenge = String::from_utf8(
        wh_get
            .into_body()
            .collect()
            .await
            .unwrap()
            .to_bytes()
            .to_vec(),
    )
    .unwrap();
    assert_eq!(challenge, "12345");

    let wh_body = json!({
        "object": "instagram",
        "entry": [{ "id": "ig_1001", "changes": [{ "field": "comments" }] }]
    })
    .to_string();
    let mut mac = HmacSha256::new_from_slice(b"meta_secret_xyz").unwrap();
    mac.update(wh_body.as_bytes());
    let valid_sig = format!("sha256={}", hex::encode(mac.finalize().into_bytes()));

    let wh_bad = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/webhooks/meta")
                .header(header::CONTENT_TYPE, "application/json")
                .header("x-hub-signature-256", "sha256=deadbeef")
                .body(Body::from(wh_body.clone()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(wh_bad.status(), StatusCode::UNAUTHORIZED);

    let wh_ok = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/webhooks/meta")
                .header(header::CONTENT_TYPE, "application/json")
                .header("x-hub-signature-256", valid_sig)
                .body(Body::from(wh_body))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(wh_ok.status(), StatusCode::OK);

    // 8. Deauthorize & Data Deletion signed_request callbacks + non-PII status lookup
    let signed = make_signed_request("meta_secret_xyz", "sys_user_42");
    let deauth = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/webhooks/meta/deauthorize")
                .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from(format!("signed_request={signed}")))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(deauth.status(), StatusCode::OK);

    let del_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/webhooks/meta/data-deletion")
                .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from(format!("signed_request={signed}")))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(del_resp.status(), StatusCode::OK);
    let del_val: Value =
        serde_json::from_slice(&del_resp.into_body().collect().await.unwrap().to_bytes()).unwrap();
    let code = del_val["confirmation_code"].as_str().unwrap();
    assert!(del_val["url"].as_str().unwrap().ends_with(code));

    let del_status = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri(format!("/api/v1/webhooks/meta/data-deletion/{code}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(del_status.status(), StatusCode::OK);
    let ds_val: Value =
        serde_json::from_slice(&del_status.into_body().collect().await.unwrap().to_bytes())
            .unwrap();
    assert_eq!(ds_val["status"], "completed");
    assert_eq!(ds_val["affected_connections"], 2);
}

async fn setup_empty_meta_app() -> (Router, tempfile::TempDir) {
    let tmp = tempfile::tempdir().unwrap();
    let db_path = tmp.path().join("ig_empty_meta.db");
    let uploads_dir = tmp.path().join("uploads");

    let config = Arc::new(Config {
        host: "127.0.0.1".to_string(),
        port: 8080,
        database_url: format!("sqlite://{}", db_path.display()),
        jwt_secret: "test-secret-that-is-longer-than-32-bytes-ig-db-settings".to_string(),
        jwt_ttl_hours: 24,
        admin_username: "admin".to_string(),
        admin_password: Some("supersecret123".to_string()),
        cors_allowed_origins: vec!["http://localhost:5173".to_string()],
        storage_kind: StorageKind::Local,
        local_storage_dir: uploads_dir.to_string_lossy().to_string(),
        public_media_base_url: "https://cdn.diformat.id".to_string(),
        r2: None,
        max_slide_bytes: 1024 * 1024,
        max_slides_per_carousel: 20,
        max_body_bytes: 10 * 1024 * 1024,
        claim_lease_seconds: 900,
        llm_base_url: None,
        llm_api_key: None,
        llm_model: "gpt-4o-mini".to_string(),
        public_intake_rate_limit_per_hour: 20,
        meta_instagram: MetaInstagramConfig::default(),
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
    (build_app(state), tmp)
}

#[tokio::test]
async fn test_instagram_db_settings_and_webhook_verify_token() {
    let (app, _tmp) = setup_empty_meta_app().await;
    let admin_token = login_admin(&app).await;

    // 1. Fresh app with empty env: admin GET /status auto-generates dfmt_wh_* token
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/api/v1/integrations/instagram/status?include_quota=false")
                .header(header::AUTHORIZATION, format!("Bearer {admin_token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let st_val: Value =
        serde_json::from_slice(&resp.into_body().collect().await.unwrap().to_bytes()).unwrap();
    assert_eq!(st_val["config"]["configured"], false);
    assert_eq!(st_val["config"]["has_webhook_verify_token"], true);
    assert_eq!(st_val["config"]["has_db_overrides"], true);
    let auto_token = st_val["config"]["webhook_verify_token"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(auto_token.starts_with("dfmt_wh_"));

    // Verify webhook handshake immediately works with auto-generated token
    let hook_ok = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri(format!(
                    "/api/v1/webhooks/meta?hub.mode=subscribe&hub.verify_token={auto_token}&hub.challenge=424242"
                ))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(hook_ok.status(), StatusCode::OK);
    let challenge = hook_ok.into_body().collect().await.unwrap().to_bytes();
    assert_eq!(&challenge[..], b"424242");

    // 2. Non-admin API key gets redacted config values and cannot PUT /config
    let key_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/api-keys")
                .header(header::AUTHORIZATION, format!("Bearer {admin_token}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({ "name": "reader-key", "scopes": ["carousels:read"] }).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(key_resp.status(), StatusCode::CREATED);
    let key_val: Value =
        serde_json::from_slice(&key_resp.into_body().collect().await.unwrap().to_bytes()).unwrap();
    let api_key = key_val["raw_key"].as_str().unwrap().to_string();

    let reader_status = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/api/v1/integrations/instagram/status?include_quota=false")
                .header(header::AUTHORIZATION, format!("Bearer {api_key}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(reader_status.status(), StatusCode::OK);
    let rs_val: Value = serde_json::from_slice(
        &reader_status
            .into_body()
            .collect()
            .await
            .unwrap()
            .to_bytes(),
    )
    .unwrap();
    assert!(rs_val["config"]["webhook_verify_token"].is_null());
    assert!(rs_val["config"]["app_id"].is_null());
    assert!(rs_val["config"]["unified_login_config_id"].is_null());

    let reader_put = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PUT")
                .uri("/api/v1/integrations/instagram/config")
                .header(header::AUTHORIZATION, format!("Bearer {api_key}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({ "webhook_verify_token": "should_fail" }).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(reader_put.status(), StatusCode::FORBIDDEN);

    // 3. Admin saves full Meta config + custom webhook verify token into SQLite
    let db_secret = "db_super_secret_meta_998877";
    let put_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PUT")
                .uri("/api/v1/integrations/instagram/config")
                .header(header::AUTHORIZATION, format!("Bearer {admin_token}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "app_id": "9988776655",
                        "app_secret": db_secret,
                        "unified_login_config_id": "1122334455",
                        "oauth_redirect_uri": "https://api.diformat.id/api/v1/integrations/instagram/oauth/callback",
                        "webhook_verify_token": "diformat_custom_token_2026"
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(put_resp.status(), StatusCode::OK);
    let put_bytes = put_resp.into_body().collect().await.unwrap().to_bytes();
    let put_text = String::from_utf8(put_bytes.to_vec()).unwrap();
    assert!(
        !put_text.contains(db_secret),
        "plaintext app_secret must never be echoed in response"
    );
    let cfg_val: Value = serde_json::from_str(&put_text).unwrap();
    assert_eq!(cfg_val["configured"], true);
    assert_eq!(cfg_val["has_app_secret"], true);
    assert_eq!(cfg_val["app_id"], "9988776655");
    assert_eq!(cfg_val["unified_login_config_id"], "1122334455");
    assert_eq!(
        cfg_val["webhook_verify_token"],
        "diformat_custom_token_2026"
    );

    // Custom token accepted, old auto-generated token rejected
    let custom_ok = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/api/v1/webhooks/meta?hub.mode=subscribe&hub.verify_token=diformat_custom_token_2026&hub.challenge=999111")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(custom_ok.status(), StatusCode::OK);

    let old_rejected = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri(format!(
                    "/api/v1/webhooks/meta?hub.mode=subscribe&hub.verify_token={auto_token}&hub.challenge=999111"
                ))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(old_rejected.status(), StatusCode::FORBIDDEN);

    // POST webhook HMAC validates using DB-encrypted app_secret
    let payload_body = serde_json::to_vec(&json!({
        "object": "instagram",
        "entry": [{
            "id": "ig_123",
            "changes": [{ "field": "comments", "value": { "id": "c_1" } }]
        }]
    }))
    .unwrap();
    let mut mac = HmacSha256::new_from_slice(db_secret.as_bytes()).unwrap();
    mac.update(&payload_body);
    let sig = format!("sha256={}", hex::encode(mac.finalize().into_bytes()));
    let hook_post = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/webhooks/meta")
                .header(header::CONTENT_TYPE, "application/json")
                .header("x-hub-signature-256", sig)
                .body(Body::from(payload_body))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(hook_post.status(), StatusCode::OK);

    // OAuth start works using DB-stored app_id, config_id, and redirect_uri
    let oauth_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/integrations/instagram/oauth/start")
                .header(header::AUTHORIZATION, format!("Bearer {admin_token}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from("{}"))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(oauth_resp.status(), StatusCode::OK);
    let oauth_val: Value =
        serde_json::from_slice(&oauth_resp.into_body().collect().await.unwrap().to_bytes())
            .unwrap();
    let auth_url = oauth_val["authorization_url"].as_str().unwrap();
    assert!(auth_url.contains("client_id=9988776655"));
    assert!(auth_url.contains("config_id=1122334455"));

    // 4. Regenerating webhook verify token rotates token while keeping app_secret intact
    let regen_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PUT")
                .uri("/api/v1/integrations/instagram/config")
                .header(header::AUTHORIZATION, format!("Bearer {admin_token}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({ "regenerate_webhook_verify_token": true }).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(regen_resp.status(), StatusCode::OK);
    let regen_val: Value =
        serde_json::from_slice(&regen_resp.into_body().collect().await.unwrap().to_bytes())
            .unwrap();
    let rotated = regen_val["webhook_verify_token"].as_str().unwrap();
    assert!(rotated.starts_with("dfmt_wh_"));
    assert_ne!(rotated, "diformat_custom_token_2026");
    assert_eq!(regen_val["has_app_secret"], true);
    assert_eq!(regen_val["configured"], true);
}

#[tokio::test]
async fn test_instagram_publish_recovery_and_async_mode() {
    let (mock_base, mock_state) = spawn_mock_meta_server().await;
    let (app, _state, _tmp) = setup_app(&mock_base).await;
    let token = login_admin(&app).await;

    // Connect Instagram account via manual-connect
    let conn_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/integrations/instagram/manual-connect")
                .header(header::AUTHORIZATION, format!("Bearer {token}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "access_token": "SUAT_RECOVERY_TOKEN_123",
                        "preferred_ig_account_id": "ig_1001"
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(conn_resp.status(), StatusCode::OK);

    // 1. Create ready 2-slide JPEG carousel matching the mock recovered caption
    let boundary = "RECOVERBOUND1";
    let mp = build_multipart(
        boundary,
        &[
            ("title", "Recovery Carousel"),
            ("caption", "Recovered Carousel Caption"),
            ("status", "ready"),
        ],
        &[
            ("slides", "s1.jpg", "image/jpeg", tiny_jpeg()),
            ("slides", "s2.jpg", "image/jpeg", tiny_jpeg()),
        ],
    );
    let c1_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/carousels")
                .header(header::AUTHORIZATION, format!("Bearer {token}"))
                .header(
                    header::CONTENT_TYPE,
                    format!("multipart/form-data; boundary={boundary}"),
                )
                .body(Body::from(mp))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(c1_resp.status(), StatusCode::CREATED);
    let c1_val: Value =
        serde_json::from_slice(&c1_resp.into_body().collect().await.unwrap().to_bytes()).unwrap();
    let c1_id = c1_val["id"].as_str().unwrap().to_string();

    // Simulate HTTP 500 on media_publish while creation_id becomes PUBLISHED and /media has the post
    mock_state
        .lock()
        .unwrap()
        .simulate_publish_500_then_published = true;

    let pub_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/v1/carousels/{c1_id}/publish-now"))
                .header(header::AUTHORIZATION, format!("Bearer {token}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(json!({ "check_quota": true }).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(pub_resp.status(), StatusCode::OK);
    let pub_val: Value =
        serde_json::from_slice(&pub_resp.into_body().collect().await.unwrap().to_bytes()).unwrap();
    assert_eq!(pub_val["status"], "published");
    assert_eq!(pub_val["ig_post_id"], "recovered_media_9001");
    assert_eq!(
        pub_val["ig_permalink"],
        "https://www.instagram.com/p/recovered_media_9001/"
    );

    // 2. Disable simulated error and verify async_mode=true returns 202 Accepted and completes
    mock_state
        .lock()
        .unwrap()
        .simulate_publish_500_then_published = false;

    let mp2 = build_multipart(
        "ASYNCBOUND1",
        &[
            ("title", "Async Publish Test"),
            ("caption", "Async mode caption"),
            ("status", "ready"),
        ],
        &[("slides", "async.jpg", "image/jpeg", tiny_jpeg())],
    );
    let c2_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/carousels")
                .header(header::AUTHORIZATION, format!("Bearer {token}"))
                .header(
                    header::CONTENT_TYPE,
                    "multipart/form-data; boundary=ASYNCBOUND1",
                )
                .body(Body::from(mp2))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(c2_resp.status(), StatusCode::CREATED);
    let c2_val: Value =
        serde_json::from_slice(&c2_resp.into_body().collect().await.unwrap().to_bytes()).unwrap();
    let c2_id = c2_val["id"].as_str().unwrap().to_string();

    let async_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/v1/carousels/{c2_id}/publish-now"))
                .header(header::AUTHORIZATION, format!("Bearer {token}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({ "check_quota": true, "async_mode": true }).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(async_resp.status(), StatusCode::ACCEPTED);

    let mut final_val = Value::Null;
    for _ in 0..20 {
        let get_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!("/api/v1/carousels/{c2_id}"))
                    .header(header::AUTHORIZATION, format!("Bearer {token}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(get_resp.status(), StatusCode::OK);
        final_val =
            serde_json::from_slice(&get_resp.into_body().collect().await.unwrap().to_bytes())
                .unwrap();
        if final_val["status"] == "published" {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }

    assert_eq!(final_val["status"], "published");
    assert!(
        final_val["ig_post_id"]
            .as_str()
            .map(|s| !s.is_empty())
            .unwrap_or(false),
        "expected non-empty ig_post_id"
    );
    assert!(
        final_val["ig_permalink"]
            .as_str()
            .map(|s| s.starts_with("https://www.instagram.com/p/"))
            .unwrap_or(false),
        "expected populated ig_permalink"
    );
}
