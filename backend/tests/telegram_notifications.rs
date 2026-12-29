use std::sync::{Arc, Mutex};

use axum::{
    body::Body,
    extract::State,
    http::{header, Request, StatusCode},
    routing::{get, post},
    Json, Router,
};
use chrono::{Duration, Utc};
use diformat_dashboard::{
    build_app,
    config::{Config, StorageKind, TelegramConfig},
    db::init_db,
    storage::{LocalStorage, StorageClient},
    AppState,
};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use tokio::net::TcpListener;
use tower::ServiceExt;

const TEST_BOT_TOKEN: &str = "999888777:AAFakeTelegramBotTokenForTestingXYZ";

#[derive(Default)]
struct MockTelegramState {
    sent_messages: Vec<Value>,
}

async fn spawn_mock_telegram_server() -> (String, Arc<Mutex<MockTelegramState>>) {
    let state = Arc::new(Mutex::new(MockTelegramState::default()));
    let bot_prefix = format!("/bot{TEST_BOT_TOKEN}");

    let app =
        Router::new()
            .route(
                &format!("{bot_prefix}/getMe"),
                get(|| async {
                    Json(json!({
                        "ok": true,
                        "result": {
                            "id": 999888777,
                            "is_bot": true,
                            "first_name": "diformat Alert Bot",
                            "username": "diformat_test_bot"
                        }
                    }))
                }),
            )
            .route(
                &format!("{bot_prefix}/getUpdates"),
                get(|| async {
                    Json(json!({
                        "ok": true,
                        "result": [{
                            "update_id": 1001,
                            "message": {
                                "message_id": 1,
                                "chat": {
                                    "id": 987654321,
                                    "first_name": "Budi",
                                    "last_name": "Executive",
                                    "username": "budiexec",
                                    "type": "private"
                                },
                                "text": "/start"
                            }
                        }]
                    }))
                }),
            )
            .route(
                &format!("{bot_prefix}/sendMessage"),
                post(
                    |State(st): State<Arc<Mutex<MockTelegramState>>>,
                     Json(payload): Json<Value>| async move {
                        st.lock().unwrap().sent_messages.push(payload);
                        Json(json!({
                            "ok": true,
                            "result": { "message_id": 42 }
                        }))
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

async fn setup_app(mock_tg_base: &str) -> (Router, AppState, tempfile::TempDir) {
    let tmp = tempfile::tempdir().unwrap();
    let db_path = tmp.path().join("tg_test.db");
    let uploads_dir = tmp.path().join("uploads");

    let config = Arc::new(Config {
        host: "127.0.0.1".to_string(),
        port: 8080,
        database_url: format!("sqlite://{}", db_path.display()),
        jwt_secret: "test-secret-that-is-longer-than-32-bytes-telegram".to_string(),
        jwt_ttl_hours: 24,
        admin_username: "admin".to_string(),
        admin_password: Some("supersecret123".to_string()),
        cors_allowed_origins: vec!["https://dashboard.diformat.id".to_string()],
        storage_kind: StorageKind::Local,
        local_storage_dir: uploads_dir.to_string_lossy().to_string(),
        public_media_base_url: "http://localhost:8080/media".to_string(),
        r2: None,
        max_slide_bytes: 1024 * 1024,
        max_slides_per_carousel: 10,
        max_body_bytes: 10 * 1024 * 1024,
        claim_lease_seconds: 900,
        llm_base_url: None,
        llm_api_key: None,
        llm_model: "gpt-4o-mini".to_string(),
        public_intake_rate_limit_per_hour: 20,
        meta_instagram: Default::default(),
        rate_limits: Default::default(),
        marketing_schedule: Default::default(),
        telegram: TelegramConfig {
            enabled: true,
            bot_token: None,
            chat_ids: Vec::new(),
            api_base_url: mock_tg_base.to_string(),
            dashboard_base_url: Some("https://dashboard.diformat.id".to_string()),
        },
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
    let val: Value =
        serde_json::from_slice(&resp.into_body().collect().await.unwrap().to_bytes()).unwrap();
    val["token"].as_str().unwrap().to_string()
}

fn build_multipart(boundary: &str, fields: &[(&str, &str)]) -> Vec<u8> {
    let mut body = Vec::new();
    for (name, value) in fields {
        body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
        body.extend_from_slice(
            format!("Content-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n")
                .as_bytes(),
        );
    }
    body.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());
    body
}

async fn wait_for_messages(
    mock_state: &Arc<Mutex<MockTelegramState>>,
    expected: usize,
) -> Vec<Value> {
    for _ in 0..40 {
        let msgs = mock_state.lock().unwrap().sent_messages.clone();
        if msgs.len() >= expected {
            return msgs;
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
    mock_state.lock().unwrap().sent_messages.clone()
}

#[tokio::test]
async fn test_telegram_setup_encryption_and_realtime_alerts() {
    let (mock_base, mock_state) = spawn_mock_telegram_server().await;
    let (app, state, _tmp) = setup_app(&mock_base).await;
    let jwt = login_admin(&app).await;

    // 1. Initial status is unconfigured
    let st_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/integrations/telegram/status")
                .header(header::AUTHORIZATION, format!("Bearer {jwt}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(st_resp.status(), StatusCode::OK);
    let st_json: Value =
        serde_json::from_slice(&st_resp.into_body().collect().await.unwrap().to_bytes()).unwrap();
    assert_eq!(st_json["configured"], false);
    assert_eq!(st_json["has_bot_token"], false);

    // 2. Auto-detect chat ID using bot token
    let detect_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/integrations/telegram/detect-chats")
                .header(header::AUTHORIZATION, format!("Bearer {jwt}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({ "bot_token": TEST_BOT_TOKEN }).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(detect_resp.status(), StatusCode::OK);
    let detect_json: Value =
        serde_json::from_slice(&detect_resp.into_body().collect().await.unwrap().to_bytes())
            .unwrap();
    assert_eq!(detect_json["bot_username"], "diformat_test_bot");
    assert_eq!(detect_json["chats"][0]["chat_id"], "987654321");

    // 3. Save config — encrypts token in SQLite and never returns raw token
    let put_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PUT")
                .uri("/api/v1/integrations/telegram/config")
                .header(header::AUTHORIZATION, format!("Bearer {jwt}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "enabled": true,
                        "bot_token": TEST_BOT_TOKEN,
                        "chat_ids": ["987654321"],
                        "dashboard_base_url": "https://dashboard.diformat.id"
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(put_resp.status(), StatusCode::OK);
    let put_text = String::from_utf8(
        put_resp
            .into_body()
            .collect()
            .await
            .unwrap()
            .to_bytes()
            .to_vec(),
    )
    .unwrap();
    assert!(!put_text.contains(TEST_BOT_TOKEN));
    let put_json: Value = serde_json::from_str(&put_text).unwrap();
    assert_eq!(put_json["configured"], true);
    assert_eq!(put_json["bot_username"], "diformat_test_bot");

    let (stored_enc,): (String,) =
        sqlx::query_as("SELECT bot_token_enc FROM telegram_settings WHERE id = 1")
            .fetch_one(&state.pool)
            .await
            .unwrap();
    assert!(stored_enc.starts_with("v1:"));
    assert!(!stored_enc.contains(TEST_BOT_TOKEN));

    // 4. Non-admin API key gets 403 on Telegram settings endpoints
    let key_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/api-keys")
                .header(header::AUTHORIZATION, format!("Bearer {jwt}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({ "name": "research-key", "scopes": ["research:read"] }).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    let key_val: Value =
        serde_json::from_slice(&key_resp.into_body().collect().await.unwrap().to_bytes()).unwrap();
    let research_key = key_val["raw_key"].as_str().unwrap().to_string();

    let forbid_status = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/integrations/telegram/status")
                .header(header::AUTHORIZATION, format!("Bearer {research_key}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(forbid_status.status(), StatusCode::FORBIDDEN);

    let forbid_put = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PUT")
                .uri("/api/v1/integrations/telegram/config")
                .header(header::AUTHORIZATION, format!("Bearer {research_key}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(json!({ "enabled": false }).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(forbid_put.status(), StatusCode::FORBIDDEN);

    // 5. Send test message and verify last_sent_at updated
    let test_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/integrations/telegram/test")
                .header(header::AUTHORIZATION, format!("Bearer {jwt}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({ "message": "Halo dari test" }).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(test_resp.status(), StatusCode::OK);
    let msgs1 = wait_for_messages(&mock_state, 1).await;
    assert_eq!(msgs1.len(), 1);
    assert_eq!(msgs1[0]["chat_id"], "987654321");
    assert!(msgs1[0]["text"]
        .as_str()
        .unwrap()
        .contains("Halo dari test"));
    assert!(msgs1[0]["reply_markup"]["inline_keyboard"][0][0]["url"]
        .as_str()
        .unwrap()
        .starts_with("https://dashboard.diformat.id/kantor"));

    // 6. Create an order -> real-time Telegram message includes client name, code, WIB deadline, document & HTTPS button
    let deadline = (Utc::now() + Duration::days(2)).to_rfc3339();
    let mp = build_multipart(
        "TGBOUND1",
        &[
            ("client_name", "Siti Rahma"),
            ("client_wa", "081234560000"),
            ("report_type", "pkl"),
            ("package_type", "paket_lengkap"),
            ("deadline_at", &deadline),
            ("raw_notes", "Logbook PKL minggu 1-4."),
            ("guideline_text", "A4, margin 4-4-3-3 cm."),
        ],
    );
    let order_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/orders")
                .header(header::AUTHORIZATION, format!("Bearer {jwt}"))
                .header(
                    header::CONTENT_TYPE,
                    "multipart/form-data; boundary=TGBOUND1",
                )
                .body(Body::from(mp))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(order_resp.status(), StatusCode::CREATED);
    let order_val: Value =
        serde_json::from_slice(&order_resp.into_body().collect().await.unwrap().to_bytes())
            .unwrap();
    let order_code = order_val["order_code"].as_str().unwrap();

    let msgs2 = wait_for_messages(&mock_state, 2).await;
    assert_eq!(msgs2.len(), 2);
    let order_text = msgs2[1]["text"].as_str().unwrap();
    assert!(order_text.contains("Siti Rahma"));
    assert!(order_text.contains(order_code));
    assert!(order_text.contains("WIB"));
    assert!(order_text.contains("Laporan PKL"));
    assert!(msgs2[1]["reply_markup"]["inline_keyboard"][0][0]["url"]
        .as_str()
        .unwrap()
        .contains("/orders/"));

    // 7. Division note on Workplace Note Board triggers real-time Telegram alert
    let note_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/workplace/notes")
                .header(header::AUTHORIZATION, format!("Bearer {research_key}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "content": "Ada 3 tren konten baru siap di-review!",
                        "color": "green"
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(note_resp.status(), StatusCode::CREATED);

    let msgs3 = wait_for_messages(&mock_state, 3).await;
    assert_eq!(msgs3.len(), 3);
    let note_text = msgs3[2]["text"].as_str().unwrap();
    assert!(note_text.contains("NOTE BOARD"));
    assert!(note_text.contains("Ada 3 tren konten baru siap di-review!"));
}
