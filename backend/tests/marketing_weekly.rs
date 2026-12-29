use std::sync::Arc;

use axum::{
    body::Body,
    http::{header, Request, StatusCode},
    routing::post,
    Json, Router,
};
use diformat_dashboard::{
    build_app,
    config::{Config, MarketingScheduleConfig, StorageKind},
    db::init_db,
    storage::{LocalStorage, StorageClient},
    AppState,
};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use tokio::net::TcpListener;
use tower::ServiceExt;

async fn setup_app(
    llm_base_url: Option<String>,
    llm_api_key: Option<String>,
) -> (Router, tempfile::TempDir) {
    let tmp = tempfile::tempdir().unwrap();
    let db_path = tmp.path().join("marketing_test.db");
    let uploads_dir = tmp.path().join("uploads");

    let config = Arc::new(Config {
        host: "127.0.0.1".to_string(),
        port: 8080,
        database_url: format!("sqlite://{}", db_path.display()),
        jwt_secret: "test-secret-that-is-longer-than-32-bytes-marketing".to_string(),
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
        max_body_bytes: 15 * 1024 * 1024,
        claim_lease_seconds: 900,
        llm_base_url,
        llm_api_key,
        llm_model: "mock-marketing-llm".to_string(),
        public_intake_rate_limit_per_hour: 5,
        meta_instagram: Default::default(),
        rate_limits: Default::default(),
        marketing_schedule: MarketingScheduleConfig {
            enabled: false,
            weekday: "monday".to_string(),
            hour_utc: 1,
        },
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

async fn json_body(resp: axum::response::Response) -> Value {
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    serde_json::from_slice(&bytes).unwrap()
}

async fn login_admin(app: &Router) -> String {
    let req = Request::builder()
        .method("POST")
        .uri("/api/v1/auth/login")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            json!({ "username": "admin", "password": "supersecret123" }).to_string(),
        ))
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    json_body(resp).await["token"].as_str().unwrap().to_string()
}

async fn create_api_key(app: &Router, admin_token: &str, name: &str, scopes: &[&str]) -> String {
    let req = Request::builder()
        .method("POST")
        .uri("/api/v1/api-keys")
        .header(header::AUTHORIZATION, format!("Bearer {admin_token}"))
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            json!({ "name": name, "scopes": scopes }).to_string(),
        ))
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::CREATED);
    json_body(resp).await["raw_key"]
        .as_str()
        .unwrap()
        .to_string()
}

async fn spawn_mock_llm_server() -> (String, tokio::task::JoinHandle<()>) {
    let banned_word = format!("{}ki", "jo");
    let app = Router::new().route(
        "/v1/chat/completions",
        post(move || {
            let banned_word = banned_word.clone();
            async move {
                let llm_payload = json!({
                    "title": "Laporan Mingguan Mock LLM",
                    "executive_summary": format!("Performa carousel stabil dan bebas layanan {banned_word} laporan."),
                    "short_note": "Note singkat mock: fokus CTA save pada carousel panduan margin minggu depan.",
                    "analysis_points": [
                        {
                            "area": "Konten Edukasi",
                            "finding": "Slide before-after menghasilkan save tertinggi minggu ini.",
                            "impact": "positive",
                            "metric_highlight": "215 saves"
                        }
                    ],
                    "action_items": [
                        "Terbitkan 2 carousel tutorial penomoran halaman Romawi/Arab",
                        "Balas semua DM masuk dalam 15 menit pertama"
                    ],
                    "top_content": [
                        {
                            "title": "Panduan Margin 4-4-3-3",
                            "format": "Carousel",
                            "metric_label": "215 saves",
                            "insight": "Konten praktis paling sering disimpan mahasiswa."
                        }
                    ]
                });
                Json(json!({
                    "id": "chatcmpl-mock",
                    "choices": [
                        {
                            "index": 0,
                            "message": {
                                "role": "assistant",
                                "content": llm_payload.to_string()
                            }
                        }
                    ]
                }))
            }
        }),
    );

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let handle = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    (format!("http://{addr}/v1"), handle)
}

#[tokio::test]
async fn test_marketing_llm_flow_and_inbox_approval() {
    let (mock_url, _server) = spawn_mock_llm_server().await;
    let (app, _tmp) = setup_app(Some(mock_url), Some("sk-test-mock".to_string())).await;
    let token = login_admin(&app).await;

    // 1. Overview shows LLM configured
    let req = Request::builder()
        .method("GET")
        .uri("/api/v1/marketing/overview")
        .header(header::AUTHORIZATION, format!("Bearer {token}"))
        .body(Body::empty())
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let overview = json_body(resp).await;
    assert_eq!(overview["llm_configured"], true);
    assert_eq!(overview["llm_model"], "mock-marketing-llm");
    assert_eq!(overview["total_reports"], 0);

    // 2. Generate weekly report via mock LLM with manual metrics
    let banned_word = format!("{}ki", "jo");
    let req = Request::builder()
        .method("POST")
        .uri("/api/v1/marketing/reports/generate")
        .header(header::AUTHORIZATION, format!("Bearer {token}"))
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            json!({
                "channel": "instagram",
                "custom_focus": "Evaluasi saves minggu ini",
                "manual_metrics": {
                    "reach": 18400,
                    "likes": 642,
                    "comments": 48,
                    "saves": 215,
                    "shares": 84,
                    "followers_total": 12450,
                    "followers_delta": 185,
                    "dm_inquiries": 27
                },
                "notify_inbox": true
            })
            .to_string(),
        ))
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::CREATED);
    let report = json_body(resp).await;
    let report_id = report["id"].as_str().unwrap().to_string();
    assert_eq!(report["llm_used"], true);
    assert_eq!(report["llm_model"], "mock-marketing-llm");
    assert_eq!(report["status"], "submitted");
    assert_eq!(report["metrics"]["saves"], 215);
    assert_eq!(report["metrics"]["dm_inquiries"], 27);
    assert!(
        !report["executive_summary"]
            .as_str()
            .unwrap()
            .to_lowercase()
            .contains(&banned_word),
        "forbidden word must be sanitized from LLM output"
    );

    // 3. Pending Inbox Permission exists for marketing_weekly_report
    let req = Request::builder()
        .method("GET")
        .uri("/api/v1/permissions?status=pending&gate_type=marketing_weekly_report")
        .header(header::AUTHORIZATION, format!("Bearer {token}"))
        .body(Body::empty())
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let perms = json_body(resp).await;
    let items = perms["items"].as_array().unwrap();
    assert_eq!(items.len(), 1);
    let perm_id = items[0]["id"].as_str().unwrap().to_string();
    assert_eq!(items[0]["entity_id"], report_id);

    // 4. Approve via Inbox Permission -> report transitions to acknowledged
    let req = Request::builder()
        .method("POST")
        .uri(format!("/api/v1/permissions/{perm_id}/decide"))
        .header(header::AUTHORIZATION, format!("Bearer {token}"))
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            json!({ "decision": "approve", "note": "Oke lanjut minggu depan" }).to_string(),
        ))
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);

    let req = Request::builder()
        .method("GET")
        .uri(format!("/api/v1/marketing/reports/{report_id}"))
        .header(header::AUTHORIZATION, format!("Bearer {token}"))
        .body(Body::empty())
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let updated = json_body(resp).await;
    assert_eq!(updated["status"], "acknowledged");
    assert_eq!(updated["executive_note"], "Oke lanjut minggu depan");
    assert!(updated["acknowledged_by"].is_string());
}

#[tokio::test]
async fn test_marketing_fallback_crud_and_api_key_scopes() {
    let (app, _tmp) = setup_app(None, None).await;
    let admin_token = login_admin(&app).await;

    let read_key = create_api_key(&app, &admin_token, "mkt-reader", &["marketing:read"]).await;
    let write_key = create_api_key(&app, &admin_token, "mkt-writer", &["marketing:write"]).await;

    // 1. marketing:read can read overview but cannot generate
    let req = Request::builder()
        .method("GET")
        .uri("/api/v1/marketing/overview")
        .header(header::AUTHORIZATION, format!("Bearer {read_key}"))
        .body(Body::empty())
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let overview = json_body(resp).await;
    assert_eq!(overview["llm_configured"], false);

    let req = Request::builder()
        .method("POST")
        .uri("/api/v1/marketing/reports/generate")
        .header(header::AUTHORIZATION, format!("Bearer {read_key}"))
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from("{}"))
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::FORBIDDEN);

    // 2. marketing:write can generate fallback report with manual metrics
    let req = Request::builder()
        .method("POST")
        .uri("/api/v1/marketing/reports/generate")
        .header(header::AUTHORIZATION, format!("Bearer {write_key}"))
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            json!({
                "channel": "all",
                "manual_metrics": {
                    "reach": 5200,
                    "likes": 190,
                    "comments": 12,
                    "saves": 64,
                    "shares": 21
                }
            })
            .to_string(),
        ))
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::CREATED);
    let report = json_body(resp).await;
    let report_id = report["id"].as_str().unwrap().to_string();
    assert_eq!(report["llm_used"], false);
    assert_eq!(report["metrics"]["reach"], 5200);
    assert_eq!(report["metrics"]["saves"], 64);

    // 3. API key cannot PATCH/DELETE (admin only)
    let req = Request::builder()
        .method("PATCH")
        .uri(format!("/api/v1/marketing/reports/{report_id}"))
        .header(header::AUTHORIZATION, format!("Bearer {write_key}"))
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(json!({ "status": "acknowledged" }).to_string()))
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::FORBIDDEN);

    // 4. Admin can PATCH note & status and then DELETE
    let req = Request::builder()
        .method("PATCH")
        .uri(format!("/api/v1/marketing/reports/{report_id}"))
        .header(header::AUTHORIZATION, format!("Bearer {admin_token}"))
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            json!({
                "status": "revision_requested",
                "short_note": "Note singkat diperbarui eksekutif.",
                "executive_note": "Tambahkan breakdown TikTok minggu depan."
            })
            .to_string(),
        ))
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let patched = json_body(resp).await;
    assert_eq!(patched["status"], "revision_requested");
    assert_eq!(patched["short_note"], "Note singkat diperbarui eksekutif.");
    assert_eq!(
        patched["executive_note"],
        "Tambahkan breakdown TikTok minggu depan."
    );

    let req = Request::builder()
        .method("DELETE")
        .uri(format!("/api/v1/marketing/reports/{report_id}"))
        .header(header::AUTHORIZATION, format!("Bearer {admin_token}"))
        .body(Body::empty())
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::NO_CONTENT);

    let req = Request::builder()
        .method("GET")
        .uri("/api/v1/marketing/reports")
        .header(header::AUTHORIZATION, format!("Bearer {admin_token}"))
        .body(Body::empty())
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let list = json_body(resp).await;
    assert_eq!(list["total"], 0);
}
