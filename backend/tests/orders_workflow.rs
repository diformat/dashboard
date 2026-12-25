use std::{
    io::{Cursor, Read},
    sync::Arc,
};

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
    docx_engine::extract_text_from_docx,
    storage::{LocalStorage, StorageClient},
    AppState,
};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use tower::ServiceExt;
use zip::ZipArchive;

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

async fn setup_app() -> (Router, tempfile::TempDir) {
    let tmp = tempfile::tempdir().unwrap();
    let db_path = tmp.path().join("orders_test.db");
    let uploads_dir = tmp.path().join("uploads");

    let config = Arc::new(Config {
        host: "127.0.0.1".to_string(),
        port: 8080,
        database_url: format!("sqlite://{}", db_path.display()),
        jwt_secret: "test-secret-that-is-longer-than-32-bytes-orders".to_string(),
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
        llm_base_url: None,
        llm_api_key: None,
        llm_model: "gpt-4o-mini".to_string(),
        public_intake_rate_limit_per_hour: 5,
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

#[tokio::test]
async fn test_full_orders_inbox_docx_qa_flywheel_flow() {
    let (app, _tmp) = setup_app().await;
    let deadline = (Utc::now() + Duration::days(2)).to_rfc3339();
    let boundary = "ORDERSBOUNDARY";

    // 1. Public unauthenticated client intake
    let mp = build_multipart(
        boundary,
        &[
            ("client_name", "Rina Kusuma"),
            ("client_wa", "081234567899"),
            ("report_type", "pkl"),
            ("package_type", "paket_lengkap"),
            ("deadline_at", &deadline),
            (
                "raw_notes",
                "Nama Rina Kusuma NIM 2024998877 dari SMKN 2 Yogyakarta melaksanakan PKL di PT Nusantara Digital selama 3 bulan. Minggu pertama melakukan analisa kebutuhan arsip dan penataan dokumen praktek. Email rina@smkn2.sch.id.",
            ),
            (
                "guideline_text",
                "Panduan laporan PKL: kertas A4, margin 4-4-3-3 cm, font Times New Roman 12 pt, spasi 1.5, halaman pengesahan sampai daftar isi pakai angka Romawi.",
            ),
        ],
        &[(
            "guideline_file",
            "panduan.txt",
            "text/plain",
            b"BAB I PENDAHULUAN\nBAB II PROFIL INSTANSI\nBAB III PELAKSANAAN PKL\nBAB IV PENUTUP\n".to_vec(),
        )],
    );

    let intake_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/public/orders")
                .header(
                    header::CONTENT_TYPE,
                    format!("multipart/form-data; boundary={boundary}"),
                )
                .body(Body::from(mp))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(intake_resp.status(), StatusCode::CREATED);
    let created_pub = json_body(intake_resp).await;
    let order_code = created_pub["order_code"].as_str().unwrap().to_string();
    assert_eq!(created_pub["status"], "intake_pending");
    assert_eq!(created_pub["urgency_level"], "prioritas");

    // Public non-PII status tracking works and does NOT leak client name/WA
    let track_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/api/v1/public/orders/{order_code}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(track_resp.status(), StatusCode::OK);
    let track_json = json_body(track_resp).await;
    assert_eq!(track_json["order_code"], order_code);
    assert!(track_json.get("client_name").is_none());
    assert!(track_json.get("client_wa").is_none());

    // Admin login & inspect order + pending Inbox Permission (order_quote)
    let jwt = login_admin(&app).await;
    let list_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/orders")
                .header(header::AUTHORIZATION, format!("Bearer {jwt}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let order_id = json_body(list_resp).await["items"][0]["id"]
        .as_str()
        .unwrap()
        .to_string();

    let perms_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/permissions?status=pending")
                .header(header::AUTHORIZATION, format!("Bearer {jwt}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let perms = json_body(perms_resp).await;
    assert_eq!(perms["pending_count"], 1);
    assert_eq!(perms["items"][0]["gate_type"], "order_quote");
    let quote_perm_id = perms["items"][0]["id"].as_str().unwrap().to_string();

    // 2. Approve Quote in Inbox Permission -> order becomes `quoted`
    let approve_quote = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/v1/permissions/{quote_perm_id}/decide"))
                .header(header::AUTHORIZATION, format!("Bearer {jwt}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(json!({ "decision": "approve" }).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(approve_quote.status(), StatusCode::OK);

    // 3. Agent 2 Stage 1: Generate Outline -> held at `outline_approval`
    let outline_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/v1/orders/{order_id}/agents/generate-outline"))
                .header(header::AUTHORIZATION, format!("Bearer {jwt}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(outline_resp.status(), StatusCode::OK);
    let outlined = json_body(outline_resp).await;
    assert_eq!(outlined["status"], "outline_approval");
    let outline_perm_id = outlined["pending_permissions"][0]["id"]
        .as_str()
        .unwrap()
        .to_string();

    // Building DOCX BEFORE outline approval MUST return 409 Conflict!
    let blocked_docx = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/v1/orders/{order_id}/agents/build-docx"))
                .header(header::AUTHORIZATION, format!("Bearer {jwt}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(blocked_docx.status(), StatusCode::CONFLICT);

    // Approve outline in Inbox Permission -> order becomes `drafting`
    let approve_outline = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/v1/permissions/{outline_perm_id}/decide"))
                .header(header::AUTHORIZATION, format!("Bearer {jwt}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(json!({ "decision": "approve" }).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(approve_outline.status(), StatusCode::OK);

    // 4. Agent 2 Stage 2: Build real programmatic .docx & verify OOXML structure
    let build_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/v1/orders/{order_id}/agents/build-docx"))
                .header(header::AUTHORIZATION, format!("Bearer {jwt}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(build_resp.status(), StatusCode::OK);

    let dl_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/api/v1/orders/{order_id}/docx"))
                .header(header::AUTHORIZATION, format!("Bearer {jwt}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(dl_resp.status(), StatusCode::OK);
    let docx_bytes = dl_resp.into_body().collect().await.unwrap().to_bytes();

    let mut archive = ZipArchive::new(Cursor::new(&docx_bytes)).unwrap();
    let mut doc_xml = String::new();
    archive
        .by_name("word/document.xml")
        .unwrap()
        .read_to_string(&mut doc_xml)
        .unwrap();
    assert!(doc_xml.contains("w:top=\"2268\""));
    assert!(doc_xml.contains("w:left=\"2268\""));
    assert!(doc_xml.contains("w:bottom=\"1701\""));
    assert!(doc_xml.contains("w:right=\"1701\""));
    assert!(doc_xml.contains("w:fmt=\"lowerRoman\""));
    assert!(doc_xml.contains("w:fmt=\"decimal\""));
    assert!(doc_xml.contains("TOC \\o \"1-3\""));

    let extracted = extract_text_from_docx(&docx_bytes).unwrap();
    assert!(extracted.contains("PERLU KONFIRMASI KLIEN"));

    // 5. Agent 3: QA Review -> order_qa in Inbox Permission
    let qa_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/v1/orders/{order_id}/agents/run-qa"))
                .header(header::AUTHORIZATION, format!("Bearer {jwt}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(qa_resp.status(), StatusCode::OK);
    let qa_order = json_body(qa_resp).await;
    assert_eq!(qa_order["status"], "qa_review");
    assert!(!qa_order["qa_report"]["typos"]
        .as_array()
        .unwrap()
        .is_empty()); // catches 'analisa' / 'praktek'
    let qa_perm_id = qa_order["pending_permissions"][0]["id"]
        .as_str()
        .unwrap()
        .to_string();

    // Approve QA -> `ready_to_send`
    let approve_qa = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/v1/permissions/{qa_perm_id}/decide"))
                .header(header::AUTHORIZATION, format!("Bearer {jwt}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(json!({ "decision": "approve" }).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(approve_qa.status(), StatusCode::OK);

    // Mark `completed_acc`
    let complete_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PATCH")
                .uri(format!("/api/v1/orders/{order_id}"))
                .header(header::AUTHORIZATION, format!("Bearer {jwt}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(json!({ "status": "completed_acc" }).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(complete_resp.status(), StatusCode::OK);

    // 6. Flywheel Bridge -> Anonymized Research Idea (0% PII leaked!)
    let fw_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/v1/orders/{order_id}/flywheel"))
                .header(header::AUTHORIZATION, format!("Bearer {jwt}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(fw_resp.status(), StatusCode::CREATED);
    let idea = json_body(fw_resp).await;
    let idea_id = idea["id"].as_str().unwrap().to_string();
    assert_eq!(idea["status"], "pending");
    assert_eq!(idea["source_type"], "order_flywheel");
    assert_eq!(idea["anonymization_report"]["pii_verified_clean"], true);
    let idea_str = idea.to_string().to_lowercase();
    assert!(!idea_str.contains("rina kusuma"));
    assert!(!idea_str.contains("081234567899"));
    assert!(!idea_str.contains("2024998877"));
    assert!(!idea_str.contains("smkn 2"));
    assert!(!idea_str.contains("nusantara digital"));

    // Promote anonymized idea -> creates draft Carousel
    let promote_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/v1/research/{idea_id}/promote"))
                .header(header::AUTHORIZATION, format!("Bearer {jwt}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(promote_resp.status(), StatusCode::CREATED);
    let carousel = json_body(promote_resp).await;
    assert_eq!(carousel["status"], "draft");
}
