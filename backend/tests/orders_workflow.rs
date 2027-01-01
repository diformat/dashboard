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

    // Public phone-verified non-PII status tracking works and does NOT leak raw client name/WA
    let track_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!(
                    "/api/v1/public/orders/{order_code}?phone=081234567899"
                ))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(track_resp.status(), StatusCode::OK);
    let track_json = json_body(track_resp).await;
    assert_eq!(track_json["order_code"], order_code);
    assert!(track_json["client_name_masked"]
        .as_str()
        .unwrap()
        .contains('*'));
    assert!(track_json["status_label"].as_str().is_some());
    assert!(track_json["progress_percent"].as_u64().unwrap() > 0);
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

#[tokio::test]
async fn test_external_worker_stage_submission_docx_and_qa_previews() {
    let (app, _tmp) = setup_app().await;
    let jwt = login_admin(&app).await;

    // 1. Create scoped API key (`orders:read`, `orders:write`)
    let key_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/api-keys")
                .header(header::AUTHORIZATION, format!("Bearer {jwt}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "name": "worker-laptop",
                        "scopes": ["orders:read", "orders:write"]
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(key_resp.status(), StatusCode::CREATED);
    let raw_key = json_body(key_resp).await["raw_key"]
        .as_str()
        .unwrap()
        .to_string();

    // 2. Create synthetic order (`intake_pending`) via multipart
    let deadline = (Utc::now() + Duration::days(5)).to_rfc3339();
    let create_mp = build_multipart(
        "CREATEORD",
        &[
            ("client_name", "Contoh Klien"),
            ("client_wa", "080000000000"),
            ("report_type", "pkl"),
            ("package_type", "paket_lengkap"),
            ("deadline_at", &deadline),
            ("raw_notes", "Catatan sintetis kegiatan lapangan."),
            (
                "guideline_text",
                "A4, margin 4-4-3-3 cm, Times New Roman 12pt.",
            ),
        ],
        &[],
    );
    let create_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/orders")
                .header(header::AUTHORIZATION, format!("Bearer {jwt}"))
                .header(
                    header::CONTENT_TYPE,
                    "multipart/form-data; boundary=CREATEORD",
                )
                .body(Body::from(create_mp))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(create_resp.status(), StatusCode::CREATED);
    let order_id = json_body(create_resp).await["id"]
        .as_str()
        .unwrap()
        .to_string();

    // 3. Worker submits Stage 1 quote -> created_by uses `agent:worker-quote`, submitted_by uses `key:worker-laptop`
    let quote_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/v1/orders/{order_id}/worker/quote"))
                .header(header::AUTHORIZATION, format!("Bearer {raw_key}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "stage": "quote",
                        "title": "[DFMT-TEST] Estimasi & Panduan Siap (Rp 120.000)",
                        "summary": "Paket Lengkap · PKL · reguler. Bahan kurang: 1 item.",
                        "agent_identity": "agent:worker-quote",
                        "extracted_guideline": {
                            "margin_cm": { "top": 4.0, "left": 4.0, "bottom": 3.0, "right": 3.0 },
                            "paper_size": "A4",
                            "font_family": "Times New Roman",
                            "font_size": 12.0,
                            "line_spacing": 1.5,
                            "roman_sections": ["Halaman Sampul", "Daftar Isi"],
                            "arabic_start_chapter": "BAB I",
                            "required_chapters": ["BAB I PENDAHULUAN", "BAB II PENUTUP"],
                            "missing_materials": ["Logo kampus"]
                        },
                        "quote_estimate": {
                            "base_price_idr": 120000,
                            "estimated_pages": 12,
                            "urgency_level": "reguler",
                            "urgency_multiplier": 0.0,
                            "urgency_fee_idr": 0,
                            "complexity_fee_idr": 0,
                            "total_price_idr": 120000,
                            "breakdown": [{ "label": "Paket Lengkap", "amount_idr": 120000 }],
                            "rationale": "Estimasi standar."
                        },
                        "wa_reply_draft": "Halo kak Contoh Klien!"
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(quote_resp.status(), StatusCode::OK);
    let q_detail = json_body(quote_resp).await;
    let q_perm = &q_detail["pending_permissions"][0];
    assert_eq!(q_perm["gate_type"], "order_quote");
    assert_eq!(q_perm["created_by"], "agent:worker-quote");
    assert_eq!(q_perm["payload"]["submitted_by"], "key:worker-laptop");
    let q_perm_id = q_perm["id"].as_str().unwrap().to_string();

    // Admin approves quote -> `quoted`
    let approve_q = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/v1/permissions/{q_perm_id}/decide"))
                .header(header::AUTHORIZATION, format!("Bearer {jwt}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(json!({ "decision": "approve" }).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(approve_q.status(), StatusCode::OK);

    // 4. Worker submits Stage 2A outline -> `outline_approval`
    let outline_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/v1/orders/{order_id}/worker/outline"))
                .header(header::AUTHORIZATION, format!("Bearer {raw_key}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "stage": "outline",
                        "title": "[DFMT-TEST] Izin Outline (2 BAB)",
                        "summary": "2 BAB siap ditinjau.",
                        "agent_identity": "agent:worker-outline",
                        "outline": [
                            {
                                "number": 1,
                                "title": "BAB I PENDAHULUAN",
                                "numbering_type": "arabic",
                                "subsections": [{
                                    "title": "1.1 Latar Belakang",
                                    "bullet_points": ["Konteks sintetis"],
                                    "needs_confirmation_items": ["Tanggal mulai"]
                                }]
                            },
                            {
                                "number": 2,
                                "title": "BAB II PENUTUP",
                                "numbering_type": "arabic",
                                "subsections": []
                            }
                        ]
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(outline_resp.status(), StatusCode::OK);
    let o_detail = json_body(outline_resp).await;
    assert_eq!(o_detail["status"], "outline_approval");
    assert_eq!(
        o_detail["pending_permissions"][0]["created_by"],
        "agent:worker-outline"
    );
    let o_perm_id = o_detail["pending_permissions"][0]["id"]
        .as_str()
        .unwrap()
        .to_string();

    // Admin approves outline -> `drafting`
    let approve_o = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/v1/permissions/{o_perm_id}/decide"))
                .header(header::AUTHORIZATION, format!("Bearer {jwt}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(json!({ "decision": "approve" }).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(approve_o.status(), StatusCode::OK);

    // 5. Submitting QA BEFORE uploading .docx must return 409 Conflict
    let qa_body = json!({
        "stage": "qa",
        "title": "[DFMT-TEST] Audit QA 94/100 — Lolos QA (v2)",
        "summary": "Build v2 · 1 hal preview.",
        "agent_identity": "agent:worker-qa",
        "build_version": "v2",
        "missing_items_wa": "Halo kak, mohon konfirmasi tanggal mulai.",
        "draft_sections": [{
            "number": 1,
            "title": "BAB I PENDAHULUAN",
            "numbering_type": "arabic",
            "subsections": [{
                "title": "1.1 Latar Belakang",
                "paragraphs": ["Paragraf sintetis [PERLU KONFIRMASI KLIEN: Tanggal mulai]."]
            }]
        }],
        "qa_report": {
            "score": 94,
            "passed": true,
            "typos": [],
            "term_consistency": [],
            "chapter_completeness": [],
            "confirmation_markers": [{
                "location": "BAB I",
                "issue": "[PERLU KONFIRMASI KLIEN: Tanggal mulai]",
                "suggestion": "Tanya klien"
            }],
            "checklist": [],
            "summary": "Lolos QA v2"
        }
    })
    .to_string();

    let qa_early = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/v1/orders/{order_id}/worker/qa"))
                .header(header::AUTHORIZATION, format!("Bearer {raw_key}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(qa_body.clone()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(qa_early.status(), StatusCode::CONFLICT);

    // 6. Upload worker-built .docx & verify download matches exact bytes
    let fake_docx = b"PK\x03\x04\x14\x00\x00\x00synthetic-worker-docx-bytes".to_vec();
    let docx_mp = build_multipart(
        "DOCXBOUND",
        &[],
        &[(
            "docx",
            "output_v2.docx",
            "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
            fake_docx.clone(),
        )],
    );
    let up_docx = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/v1/orders/{order_id}/docx"))
                .header(header::AUTHORIZATION, format!("Bearer {raw_key}"))
                .header(
                    header::CONTENT_TYPE,
                    "multipart/form-data; boundary=DOCXBOUND",
                )
                .body(Body::from(docx_mp))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(up_docx.status(), StatusCode::OK);
    assert_eq!(json_body(up_docx).await["filename"], "output_v2.docx");

    // 7. Upload 2 QA preview PNGs, then upload 1 PNG again to verify replacement
    // Minimal valid 1x1 PNG bytes
    let png_1x1: Vec<u8> = vec![
        0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44,
        0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F,
        0x15, 0xC4, 0x89, 0x00, 0x00, 0x00, 0x0A, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0x00,
        0x01, 0x00, 0x00, 0x05, 0x00, 0x01, 0x0D, 0x0A, 0x2D, 0xB4, 0x00, 0x00, 0x00, 0x00, 0x49,
        0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
    ];
    let prev_mp1 = build_multipart(
        "PREVBOUND1",
        &[],
        &[
            ("previews", "page-01.png", "image/png", png_1x1.clone()),
            ("previews", "page-02.png", "image/png", png_1x1.clone()),
        ],
    );
    let p_resp1 = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/v1/orders/{order_id}/qa-previews"))
                .header(header::AUTHORIZATION, format!("Bearer {raw_key}"))
                .header(
                    header::CONTENT_TYPE,
                    "multipart/form-data; boundary=PREVBOUND1",
                )
                .body(Body::from(prev_mp1))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(p_resp1.status(), StatusCode::OK);
    assert_eq!(json_body(p_resp1).await["count"], 2);

    let prev_mp2 = build_multipart(
        "PREVBOUND2",
        &[],
        &[("previews", "page-01.png", "image/png", png_1x1)],
    );
    let p_resp2 = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/v1/orders/{order_id}/qa-previews"))
                .header(header::AUTHORIZATION, format!("Bearer {raw_key}"))
                .header(
                    header::CONTENT_TYPE,
                    "multipart/form-data; boundary=PREVBOUND2",
                )
                .body(Body::from(prev_mp2))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(p_resp2.status(), StatusCode::OK);
    assert_eq!(json_body(p_resp2).await["count"], 1);

    // 8. Submit QA -> `qa_review`, preview_urls populated (1 replaced preview)
    let qa_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/v1/orders/{order_id}/worker/qa"))
                .header(header::AUTHORIZATION, format!("Bearer {raw_key}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(qa_body))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(qa_resp.status(), StatusCode::OK);
    let qa_detail = json_body(qa_resp).await;
    assert_eq!(qa_detail["status"], "qa_review");
    assert_eq!(qa_detail["files"].as_array().unwrap().len(), 1);
    let qa_perm = &qa_detail["pending_permissions"][0];
    assert_eq!(qa_perm["created_by"], "agent:worker-qa");
    assert_eq!(
        qa_perm["payload"]["preview_urls"].as_array().unwrap().len(),
        1
    );
    assert_eq!(
        qa_perm["payload"]["missing_items_wa"],
        "Halo kak, mohon konfirmasi tanggal mulai."
    );
    let qa_perm_id = qa_perm["id"].as_str().unwrap().to_string();

    // Download .docx returns exact uploaded worker bytes
    let dl_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri(format!("/api/v1/orders/{order_id}/docx"))
                .header(header::AUTHORIZATION, format!("Bearer {raw_key}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(dl_resp.status(), StatusCode::OK);
    let dl_bytes = dl_resp.into_body().collect().await.unwrap().to_bytes();
    assert_eq!(dl_bytes.as_ref(), fake_docx.as_slice());

    // Admin approves QA -> `ready_to_send`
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

    let final_get = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri(format!("/api/v1/orders/{order_id}"))
                .header(header::AUTHORIZATION, format!("Bearer {jwt}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(json_body(final_get).await["status"], "ready_to_send");
}

#[tokio::test]
async fn test_customer_order_read_phone_verification_and_rate_limit() {
    let (app, _tmp) = setup_app().await;
    let deadline = (Utc::now() + Duration::days(4)).to_rfc3339();
    let boundary = "CUSTREADBOUNDARY";

    let mp = build_multipart(
        boundary,
        &[
            ("client_name", "Budi Santoso"),
            ("client_wa", "081234567890"),
            ("report_type", "kkn"),
            ("package_type", "paket_rapi"),
            ("deadline_at", &deadline),
            ("raw_notes", "Catatan kegiatan KKN selama satu bulan."),
            (
                "guideline_text",
                "Kertas A4, margin 4-4-3-3 cm, Times New Roman 12 pt, spasi 1.5.",
            ),
        ],
        &[],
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
    let order_code = json_body(intake_resp).await["order_code"]
        .as_str()
        .unwrap()
        .to_string();

    // Missing phone returns 400
    let missing_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/api/v1/public/orders/{order_code}"))
                .header("cf-connecting-ip", "198.51.100.1")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(missing_resp.status(), StatusCode::BAD_REQUEST);

    // Wrong phone returns 404 (uniform error to avoid order enumeration)
    let wrong_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!(
                    "/api/v1/public/orders/{order_code}?phone=081234567899"
                ))
                .header("cf-connecting-ip", "198.51.100.1")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(wrong_resp.status(), StatusCode::NOT_FOUND);

    // Normalized Indonesian phone via GET succeeds with enriched non-PII payload
    let get_ok = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!(
                    "/api/v1/public/orders/{order_code}?phone=%2B62%20812-3456-7890"
                ))
                .header("cf-connecting-ip", "198.51.100.1")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(get_ok.status(), StatusCode::OK);
    let get_json = json_body(get_ok).await;
    assert_eq!(get_json["order_code"], order_code);
    assert!(get_json["client_name_masked"]
        .as_str()
        .unwrap()
        .contains('*'));
    assert!(get_json["status_label"].as_str().is_some());
    assert!(get_json["progress_percent"].as_u64().unwrap() > 0);
    assert!(get_json.get("client_name").is_none());
    assert!(get_json.get("client_wa").is_none());

    // Normalized Indonesian phone via POST on the exact same path also succeeds
    let post_ok = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/v1/public/orders/{order_code}"))
                .header(header::CONTENT_TYPE, "application/json")
                .header("cf-connecting-ip", "198.51.100.1")
                .body(Body::from(
                    json!({ "phone": "+62 812-3456-7890" }).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(post_ok.status(), StatusCode::OK);
    let post_json = json_body(post_ok).await;
    assert_eq!(post_json["order_code"], order_code);
    assert!(post_json["client_name_masked"]
        .as_str()
        .unwrap()
        .contains('*'));
    assert!(post_json.get("client_name").is_none());
    assert!(post_json.get("client_wa").is_none());

    // Rate limit enforcement: 30 allowed per window for a fresh IP, 31st returns 429 + Retry-After
    for _ in 0..30 {
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/api/v1/public/orders/{order_code}"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .header("cf-connecting-ip", "198.51.100.9")
                    .body(Body::from(json!({ "phone": "081234567890" }).to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
    }

    let blocked = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/v1/public/orders/{order_code}"))
                .header(header::CONTENT_TYPE, "application/json")
                .header("cf-connecting-ip", "198.51.100.9")
                .body(Body::from(json!({ "phone": "081234567890" }).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(blocked.status(), StatusCode::TOO_MANY_REQUESTS);
    let retry_after: u64 = blocked
        .headers()
        .get(header::RETRY_AFTER)
        .expect("missing Retry-After header")
        .to_str()
        .unwrap()
        .parse()
        .unwrap();
    assert!(retry_after > 0);
    let err_json = json_body(blocked).await;
    assert_eq!(err_json["error"]["code"], "too_many_requests");
}

#[tokio::test]
async fn test_executive_client_files_state_rollback_and_revision_log() {
    let (app, _tmp) = setup_app().await;
    let jwt = login_admin(&app).await;

    // Create a scoped orders:write API key (non-admin) to verify 403 on Executive-only routes
    let key_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/api-keys")
                .header(header::AUTHORIZATION, format!("Bearer {jwt}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({ "name": "ext-worker", "scopes": ["orders:read", "orders:write"] })
                        .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(key_resp.status(), StatusCode::CREATED);
    let worker_key = json_body(key_resp).await["raw_key"]
        .as_str()
        .unwrap()
        .to_string();

    let png_1x1: Vec<u8> = vec![
        0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44,
        0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F,
        0x15, 0xC4, 0x89, 0x00, 0x00, 0x00, 0x0A, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0x00,
        0x01, 0x00, 0x00, 0x05, 0x00, 0x01, 0x0D, 0x0A, 0x2D, 0xB4, 0x00, 0x00, 0x00, 0x00, 0x49,
        0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
    ];

    // Create order with initial raw_notes v1, raw_docx txt v1, and 1 initial photo
    let deadline = (Utc::now() + Duration::days(5)).to_rfc3339();
    let mp = build_multipart(
        "EXECBOUND1",
        &[
            ("client_name", "Dina Lestari"),
            ("client_wa", "081298765432"),
            ("report_type", "pkl"),
            ("package_type", "paket_lengkap"),
            ("deadline_at", &deadline),
            ("raw_notes", "Catatan mentah versi 1 sebelum revisi klien."),
            (
                "guideline_text",
                "Kertas A4, margin 4-4-3-3 cm, Times New Roman 12 pt, spasi 1.5.",
            ),
        ],
        &[
            (
                "raw_docx",
                "draft_lama.txt",
                "text/plain",
                b"ISI_LAMA_DOKUMEN_V1".to_vec(),
            ),
            ("photos", "foto_awal.png", "image/png", png_1x1.clone()),
        ],
    );
    let create_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/orders")
                .header(header::AUTHORIZATION, format!("Bearer {jwt}"))
                .header(
                    header::CONTENT_TYPE,
                    "multipart/form-data; boundary=EXECBOUND1",
                )
                .body(Body::from(mp))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(create_resp.status(), StatusCode::CREATED);
    let created = json_body(create_resp).await;
    let order_id = created["id"].as_str().unwrap().to_string();
    let files_init = created["files"].as_array().unwrap();
    let raw_file_id = files_init
        .iter()
        .find(|f| f["file_kind"] == "raw_docx")
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    let photo_file_id = files_init
        .iter()
        .find(|f| f["file_kind"] == "photo")
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(created["raw_docx_extracted_text"]
        .as_str()
        .unwrap()
        .contains("ISI_LAMA_DOKUMEN_V1"));

    // Non-admin API key with orders:write must get 403 on Executive-only endpoints
    let rep_mp_forbid = build_multipart(
        "FORBIDREP",
        &[],
        &[("file", "baru.txt", "text/plain", b"x".to_vec())],
    );
    let forbid_put = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PUT")
                .uri(format!("/api/v1/orders/{order_id}/files/{raw_file_id}"))
                .header(header::AUTHORIZATION, format!("Bearer {worker_key}"))
                .header(
                    header::CONTENT_TYPE,
                    "multipart/form-data; boundary=FORBIDREP",
                )
                .body(Body::from(rep_mp_forbid))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(forbid_put.status(), StatusCode::FORBIDDEN);

    let forbid_del = app
        .clone()
        .oneshot(
            Request::builder()
                .method("DELETE")
                .uri(format!("/api/v1/orders/{order_id}/files/{photo_file_id}"))
                .header(header::AUTHORIZATION, format!("Bearer {worker_key}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(forbid_del.status(), StatusCode::FORBIDDEN);

    let forbid_state = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/v1/orders/{order_id}/state"))
                .header(header::AUTHORIZATION, format!("Bearer {worker_key}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(json!({ "target_status": "quoted" }).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(forbid_state.status(), StatusCode::FORBIDDEN);

    // Move order forward to `drafting` via outline approval
    let quote_perm_id = created["pending_permissions"][0]["id"]
        .as_str()
        .unwrap()
        .to_string();
    let app_q = app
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
    assert_eq!(app_q.status(), StatusCode::OK);

    let gen_outline = app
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
    assert_eq!(gen_outline.status(), StatusCode::OK);
    let outline_perm_id = json_body(gen_outline).await["pending_permissions"][0]["id"]
        .as_str()
        .unwrap()
        .to_string();

    let app_o = app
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
    assert_eq!(app_o.status(), StatusCode::OK);

    // Cycle 1: Upload docx v1 + 2 QA preview PNGs + submit QA v1 -> creates Rev #1
    let docx_v1 = b"PK\x03\x04\x14\x00\x00\x00cycle-1-docx-v1-bytes".to_vec();
    let up_v1 = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/v1/orders/{order_id}/docx"))
                .header(header::AUTHORIZATION, format!("Bearer {worker_key}"))
                .header(header::CONTENT_TYPE, "multipart/form-data; boundary=DOCXV1")
                .body(Body::from(build_multipart(
                    "DOCXV1",
                    &[],
                    &[(
                        "docx",
                        "laporan_v1.docx",
                        "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
                        docx_v1.clone(),
                    )],
                )))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(up_v1.status(), StatusCode::OK);

    let pv_v1 = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/v1/orders/{order_id}/qa-previews"))
                .header(header::AUTHORIZATION, format!("Bearer {worker_key}"))
                .header(header::CONTENT_TYPE, "multipart/form-data; boundary=PVV1")
                .body(Body::from(build_multipart(
                    "PVV1",
                    &[],
                    &[
                        ("previews", "v1-p1.png", "image/png", png_1x1.clone()),
                        ("previews", "v1-p2.png", "image/png", png_1x1.clone()),
                    ],
                )))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(pv_v1.status(), StatusCode::OK);

    let qa_v1_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/v1/orders/{order_id}/worker/qa"))
                .header(header::AUTHORIZATION, format!("Bearer {worker_key}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "build_version": "v1",
                        "qa_report": {
                            "score": 82,
                            "passed": true,
                            "typos": [],
                            "term_consistency": [],
                            "chapter_completeness": [],
                            "confirmation_markers": [],
                            "checklist": [],
                            "summary": "QA putaran 1"
                        }
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(qa_v1_resp.status(), StatusCode::OK);
    let qa_v1 = json_body(qa_v1_resp).await;
    assert_eq!(qa_v1["revisions"].as_array().unwrap().len(), 1);
    let rev1 = &qa_v1["revisions"][0];
    let rev1_id = rev1["id"].as_str().unwrap().to_string();
    assert_eq!(rev1["revision_number"], 1);
    assert_eq!(
        rev1["raw_notes_snapshot"],
        "Catatan mentah versi 1 sebelum revisi klien."
    );
    let rev1_preview_urls: Vec<String> = rev1["qa_preview_files"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["url"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(rev1_preview_urls.len(), 2);

    // Move to completed_acc to verify completed_at gets cleared on rollback
    let to_done = app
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
    assert_eq!(to_done.status(), StatusCode::OK);
    assert!(json_body(to_done).await["completed_at"].is_string());

    // Executive edits client files: add missing photo, replace raw_docx, delete initial photo
    let add_photo = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/v1/orders/{order_id}/files"))
                .header(header::AUTHORIZATION, format!("Bearer {jwt}"))
                .header(
                    header::CONTENT_TYPE,
                    "multipart/form-data; boundary=ADDPHOTO",
                )
                .body(Body::from(build_multipart(
                    "ADDPHOTO",
                    &[],
                    &[("photos", "foto_susulan.png", "image/png", png_1x1.clone())],
                )))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(add_photo.status(), StatusCode::OK);

    let replace_raw = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PUT")
                .uri(format!("/api/v1/orders/{order_id}/files/{raw_file_id}"))
                .header(header::AUTHORIZATION, format!("Bearer {jwt}"))
                .header(
                    header::CONTENT_TYPE,
                    "multipart/form-data; boundary=REPLRAW",
                )
                .body(Body::from(build_multipart(
                    "REPLRAW",
                    &[("file_kind", "raw_docx")],
                    &[(
                        "file",
                        "draft_baru_v2.txt",
                        "text/plain",
                        b"ISI_BARU_REVISI_V2".to_vec(),
                    )],
                )))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(replace_raw.status(), StatusCode::OK);
    let rep_json = json_body(replace_raw).await;
    let extracted_after_replace = rep_json["raw_docx_extracted_text"].as_str().unwrap();
    assert!(extracted_after_replace.contains("ISI_BARU_REVISI_V2"));
    assert!(!extracted_after_replace.contains("ISI_LAMA_DOKUMEN_V1"));

    let del_photo = app
        .clone()
        .oneshot(
            Request::builder()
                .method("DELETE")
                .uri(format!("/api/v1/orders/{order_id}/files/{photo_file_id}"))
                .header(header::AUTHORIZATION, format!("Bearer {jwt}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(del_photo.status(), StatusCode::OK);
    let del_json = json_body(del_photo).await;
    assert!(!del_json["files"]
        .as_array()
        .unwrap()
        .iter()
        .any(|f| f["id"] == photo_file_id));

    // Executive updates raw_notes to v2 (should NOT create duplicate rev since v1 already archived)
    let upd_notes = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PATCH")
                .uri(format!("/api/v1/orders/{order_id}"))
                .header(header::AUTHORIZATION, format!("Bearer {jwt}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({ "raw_notes": "Catatan mentah versi 2 (Source of Truth terbaru)." })
                        .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(upd_notes.status(), StatusCode::OK);
    assert_eq!(
        json_body(upd_notes).await["revisions"]
            .as_array()
            .unwrap()
            .len(),
        1
    );

    // Rollback completed_acc -> drafting with reason: clears completed_at, no duplicate rev
    let rollback_1 = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/v1/orders/{order_id}/state"))
                .header(header::AUTHORIZATION, format!("Bearer {jwt}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "target_status": "drafting",
                        "reason": "Revisi klien ronde 2"
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(rollback_1.status(), StatusCode::OK);
    let rb1_json = json_body(rollback_1).await;
    assert_eq!(rb1_json["status"], "drafting");
    assert!(rb1_json["completed_at"].is_null());
    assert_eq!(rb1_json["revisions"].as_array().unwrap().len(), 1);

    // Cycle 2: Upload docx v2 + 1 QA preview PNG + submit QA v2 -> creates Rev #2
    let docx_v2 = b"PK\x03\x04\x14\x00\x00\x00cycle-2-docx-v2-bytes-updated".to_vec();
    let up_v2 = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/v1/orders/{order_id}/docx"))
                .header(header::AUTHORIZATION, format!("Bearer {worker_key}"))
                .header(header::CONTENT_TYPE, "multipart/form-data; boundary=DOCXV2")
                .body(Body::from(build_multipart(
                    "DOCXV2",
                    &[],
                    &[(
                        "docx",
                        "laporan_v2.docx",
                        "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
                        docx_v2.clone(),
                    )],
                )))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(up_v2.status(), StatusCode::OK);

    let pv_v2 = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/v1/orders/{order_id}/qa-previews"))
                .header(header::AUTHORIZATION, format!("Bearer {worker_key}"))
                .header(header::CONTENT_TYPE, "multipart/form-data; boundary=PVV2")
                .body(Body::from(build_multipart(
                    "PVV2",
                    &[],
                    &[("previews", "v2-p1.png", "image/png", png_1x1.clone())],
                )))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(pv_v2.status(), StatusCode::OK);

    let qa_v2_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/v1/orders/{order_id}/worker/qa"))
                .header(header::AUTHORIZATION, format!("Bearer {worker_key}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "build_version": "v2",
                        "qa_report": {
                            "score": 96,
                            "passed": true,
                            "typos": [],
                            "term_consistency": [],
                            "chapter_completeness": [],
                            "confirmation_markers": [],
                            "checklist": [],
                            "summary": "QA putaran 2 lolos"
                        }
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(qa_v2_resp.status(), StatusCode::OK);
    let qa_v2 = json_body(qa_v2_resp).await;
    assert_eq!(
        qa_v2["raw_notes"],
        "Catatan mentah versi 2 (Source of Truth terbaru)."
    );
    assert_eq!(qa_v2["revisions"].as_array().unwrap().len(), 2);
    assert_eq!(qa_v2["revisions"][0]["revision_number"], 2);
    assert_eq!(qa_v2["revisions"][1]["revision_number"], 1);
    assert_eq!(
        qa_v2["revisions"][1]["raw_notes_snapshot"],
        "Catatan mentah versi 1 sebelum revisi klien."
    );
    let active_qa_previews: usize = qa_v2["files"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|f| f["file_kind"] == "qa_preview")
        .count();
    assert_eq!(active_qa_previews, 1);

    // Rev #1 docx download still returns exact cycle-1 bytes
    let rev1_dl = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri(format!(
                    "/api/v1/orders/{order_id}/revisions/{rev1_id}/docx"
                ))
                .header(header::AUTHORIZATION, format!("Bearer {jwt}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(rev1_dl.status(), StatusCode::OK);
    let rev1_bytes = rev1_dl.into_body().collect().await.unwrap().to_bytes();
    assert_eq!(rev1_bytes.as_ref(), docx_v1.as_slice());

    // Rev #1 preview image URLs are STILL accessible (200 OK) even after v2 replacement
    for url in rev1_preview_urls {
        let path = url.strip_prefix("http://localhost:8080").unwrap_or(&url);
        let pv_get = app
            .clone()
            .oneshot(Request::builder().uri(path).body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(pv_get.status(), StatusCode::OK);
    }

    // Active order has pending `order_qa` permission; rolling back qa_review -> quoted closes it
    assert_eq!(qa_v2["pending_permissions"].as_array().unwrap().len(), 1);
    let rollback_2 = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/v1/orders/{order_id}/state"))
                .header(header::AUTHORIZATION, format!("Bearer {jwt}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "target_status": "quoted",
                        "reason": "Kembali susun outline ulang"
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(rollback_2.status(), StatusCode::OK);
    let rb2_json = json_body(rollback_2).await;
    assert_eq!(rb2_json["status"], "quoted");
    assert_eq!(rb2_json["pending_permissions"].as_array().unwrap().len(), 0);
}

#[tokio::test]
async fn test_order_permission_enrichment_and_workplace_notes() {
    let (app, _tmp) = setup_app().await;
    let jwt = login_admin(&app).await;

    // 1. Create an order and verify GET /api/v1/permissions enriches order metadata
    let deadline = (Utc::now() + Duration::days(3)).to_rfc3339();
    let mp = build_multipart(
        "ENRICHBOUND1",
        &[
            ("client_name", "Raka Pratama"),
            ("client_wa", "081211122233"),
            ("report_type", "kkn"),
            ("package_type", "paket_lengkap"),
            ("deadline_at", &deadline),
            ("raw_notes", "Logbook KKN Desa Makmur minggu 1-4."),
            (
                "guideline_text",
                "A4, margin 4-4-3-3 cm, Times New Roman 12 pt.",
            ),
        ],
        &[],
    );
    let create_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/orders")
                .header(header::AUTHORIZATION, format!("Bearer {jwt}"))
                .header(
                    header::CONTENT_TYPE,
                    "multipart/form-data; boundary=ENRICHBOUND1",
                )
                .body(Body::from(mp))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(create_resp.status(), StatusCode::CREATED);
    let order = json_body(create_resp).await;
    let order_code = order["order_code"].as_str().unwrap().to_string();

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
    assert_eq!(perms_resp.status(), StatusCode::OK);
    let perms_json = json_body(perms_resp).await;
    let order_perm = perms_json["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["entity_type"] == "order")
        .expect("expected order permission");
    assert_eq!(order_perm["payload"]["client_name"], "Raka Pratama");
    assert_eq!(order_perm["payload"]["order_code"], order_code);
    assert_eq!(order_perm["payload"]["deadline_at"], deadline);
    assert_eq!(order_perm["payload"]["report_type"], "kkn");
    assert_eq!(order_perm["payload"]["package_type"], "paket_lengkap");
    assert!(order_perm["payload"]
        .get("generated_docx_filename")
        .is_some());

    // 2. Create a non-admin API key with ONLY research:read scope
    let key_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/api-keys")
                .header(header::AUTHORIZATION, format!("Bearer {jwt}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({ "name": "research-reader", "scopes": ["research:read"] }).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(key_resp.status(), StatusCode::CREATED);
    let research_key = json_body(key_resp).await["raw_key"]
        .as_str()
        .unwrap()
        .to_string();

    // 3. Executive posts a pinned note on Workplace Note Board
    let exec_note_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/workplace/notes")
                .header(header::AUTHORIZATION, format!("Bearer {jwt}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "content": "Prioritaskan audit QA klien deadline besok pagi.",
                        "author_role": "executive",
                        "color": "yellow"
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(exec_note_resp.status(), StatusCode::CREATED);
    let exec_note = json_body(exec_note_resp).await;
    let exec_note_id = exec_note["id"].as_str().unwrap().to_string();
    assert_eq!(exec_note["author_role"], "executive");
    assert_eq!(exec_note["author_label"], "Executive");
    assert_eq!(exec_note["pinned"], true);

    // 4. API key with unrelated scope (research:read) can READ Executive's note
    let list_by_key = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/workplace/notes")
                .header(header::AUTHORIZATION, format!("Bearer {research_key}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(list_by_key.status(), StatusCode::OK);
    let list_json = json_body(list_by_key).await;
    assert_eq!(list_json["max_board_slots"], 8);
    assert_eq!(list_json["items"].as_array().unwrap().len(), 1);
    assert_eq!(
        list_json["items"][0]["content"],
        "Prioritaskan audit QA klien deadline besok pagi."
    );

    // 5. Same research:read key can POST its own note (role auto-inferred as researcher)
    let div_note_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/workplace/notes")
                .header(header::AUTHORIZATION, format!("Bearer {research_key}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "content": "2 ide studi kasus baru sudah siap di meja ACC.",
                        "color": "green"
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(div_note_resp.status(), StatusCode::CREATED);
    let div_note = json_body(div_note_resp).await;
    let div_note_id = div_note["id"].as_str().unwrap().to_string();
    assert_eq!(div_note["author_role"], "researcher");
    assert_eq!(div_note["author_label"], "research-reader");

    // 6. Research key CANNOT edit or delete Executive's note (403 Forbidden)
    let forbid_del = app
        .clone()
        .oneshot(
            Request::builder()
                .method("DELETE")
                .uri(format!("/api/v1/workplace/notes/{exec_note_id}"))
                .header(header::AUTHORIZATION, format!("Bearer {research_key}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(forbid_del.status(), StatusCode::FORBIDDEN);

    // 7. Research key CAN delete its own note, and Executive can update & delete its own note
    let patch_exec = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PATCH")
                .uri(format!("/api/v1/workplace/notes/{exec_note_id}"))
                .header(header::AUTHORIZATION, format!("Bearer {jwt}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({ "content": "Update: fokus QA Raka Pratama dulu.", "color": "teal" })
                        .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(patch_exec.status(), StatusCode::OK);
    let patched = json_body(patch_exec).await;
    assert_eq!(patched["color"], "teal");
    assert_eq!(patched["content"], "Update: fokus QA Raka Pratama dulu.");

    let del_own = app
        .clone()
        .oneshot(
            Request::builder()
                .method("DELETE")
                .uri(format!("/api/v1/workplace/notes/{div_note_id}"))
                .header(header::AUTHORIZATION, format!("Bearer {research_key}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(del_own.status(), StatusCode::NO_CONTENT);

    let del_exec = app
        .clone()
        .oneshot(
            Request::builder()
                .method("DELETE")
                .uri(format!("/api/v1/workplace/notes/{exec_note_id}"))
                .header(header::AUTHORIZATION, format!("Bearer {jwt}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(del_exec.status(), StatusCode::NO_CONTENT);
}

#[tokio::test]
async fn wa_sync_and_hardened_photo_upload_flow() {
    let (app, _tmp) = setup_app().await;
    let jwt = login_admin(&app).await;

    // 1. Create an order
    let boundary = "----WA-SYNC-BOUNDARY";
    let body = build_multipart(
        boundary,
        &[
            ("client_name", "Rina Kusuma"),
            ("client_wa", "081277778888"),
            ("report_type", "pkl"),
            ("package_type", "paket_lengkap"),
            ("deadline_at", "2099-02-01T10:00:00Z"),
            ("raw_notes", "Catatan singkat hari pertama PKL saja."),
            (
                "guideline_text",
                "A4 margin 4-4-3-3 Times New Roman 12pt spasi 1.5",
            ),
        ],
        &[],
    );
    let create_res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/orders")
                .header(header::AUTHORIZATION, format!("Bearer {jwt}"))
                .header(
                    header::CONTENT_TYPE,
                    format!("multipart/form-data; boundary={boundary}"),
                )
                .body(Body::from(body))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(create_res.status(), StatusCode::CREATED);
    let created = json_body(create_res).await;
    let order_id = created["id"].as_str().unwrap().to_string();

    // 2. Submit a worker quote whose wa_reply_draft falsely claims "udah lengkap"
    let quote_res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/v1/orders/{order_id}/worker/quote"))
                .header(header::AUTHORIZATION, format!("Bearer {jwt}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "stage": "quote",
                        "extracted_guideline": {
                            "margin_cm": { "top": 4.0, "left": 4.0, "bottom": 3.0, "right": 3.0 },
                            "paper_size": "A4",
                            "font_family": "Times New Roman",
                            "font_size": 12.0,
                            "line_spacing": 1.5,
                            "roman_sections": ["Halaman Pengesahan", "Daftar Isi"],
                            "arabic_start_chapter": "BAB I PENDAHULUAN",
                            "required_chapters": ["BAB I PENDAHULUAN", "BAB II PROFIL"],
                            "missing_materials": ["Logo kampus resmi belum dikirim"]
                        },
                        "quote_estimate": {
                            "base_price_idr": 120000,
                            "estimated_pages": 14,
                            "urgency_level": "reguler",
                            "urgency_multiplier": 0.0,
                            "urgency_fee_idr": 0,
                            "complexity_fee_idr": 0,
                            "total_price_idr": 120000,
                            "breakdown": [{ "label": "Paket Lengkap", "amount_idr": 120000 }],
                            "rationale": "Standar."
                        },
                        "wa_reply_draft": "Halo kak Rina! Semua bahan utama udah lengkap nih, siap gas!"
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(quote_res.status(), StatusCode::OK);
    let q_json = json_body(quote_res).await;
    let q_wa = q_json["wa_reply_draft"].as_str().unwrap();
    assert!(
        !q_wa.to_lowercase().contains("udah lengkap"),
        "WA draft must not falsely claim complete: {q_wa}"
    );
    assert!(q_wa.contains("Logo kampus resmi belum dikirim"));

    // Move order to quoted by approving quote gate
    let q_perm_id = q_json["pending_permissions"][0]["id"]
        .as_str()
        .unwrap()
        .to_string();
    let app_q = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/v1/permissions/{q_perm_id}/decide"))
                .header(header::AUTHORIZATION, format!("Bearer {jwt}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(json!({ "decision": "approve" }).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(app_q.status(), StatusCode::OK);

    // 3. Submit outline with yellow needs_confirmation_items -> syncs wa_reply_draft & missing_items_wa
    let outline_res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/v1/orders/{order_id}/worker/outline"))
                .header(header::AUTHORIZATION, format!("Bearer {jwt}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "stage": "outline",
                        "outline": [
                            {
                                "number": 1,
                                "title": "BAB II PROFIL",
                                "numbering_type": "arabic",
                                "subsections": [{
                                    "title": "2.1 Profil Instansi",
                                    "bullet_points": ["Visi misi"],
                                    "needs_confirmation_items": ["Struktur organisasi terbaru"]
                                }]
                            }
                        ]
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(outline_res.status(), StatusCode::OK);
    let o_json = json_body(outline_res).await;
    let o_wa = o_json["wa_reply_draft"].as_str().unwrap();
    assert!(o_wa.contains("Struktur organisasi terbaru"));
    let o_perm_missing = o_json["pending_permissions"][0]["payload"]["missing_items_wa"]
        .as_str()
        .unwrap();
    assert!(o_perm_missing.contains("Struktur organisasi terbaru"));

    // 4. Upload .jfif photo and extensionless JPEG via magic bytes
    let tiny_jpeg = vec![
        0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10, b'J', b'F', b'I', b'F', 0x00, 0x01, 0x01, 0x00, 0x00,
        0x01, 0x00, 0x01, 0x00, 0x00, 0xFF, 0xD9,
    ];
    let p_boundary = "----PHOTO-HARDEN";
    let p_body = build_multipart(
        p_boundary,
        &[],
        &[
            ("photo", "wa_download.jfif", "image/jpeg", tiny_jpeg.clone()),
            (
                "photo",
                "camera_blob",
                "application/octet-stream",
                tiny_jpeg,
            ),
        ],
    );
    let up_res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/v1/orders/{order_id}/files"))
                .header(header::AUTHORIZATION, format!("Bearer {jwt}"))
                .header(
                    header::CONTENT_TYPE,
                    format!("multipart/form-data; boundary={p_boundary}"),
                )
                .body(Body::from(p_body))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(up_res.status(), StatusCode::OK);
    let up_json = json_body(up_res).await;
    let photos: Vec<&serde_json::Value> = up_json["files"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|f| f["file_kind"] == "photo")
        .collect();
    assert_eq!(photos.len(), 2);
}

#[tokio::test]
async fn test_audit_security_and_consistency_regressions() {
    let (app, _tmp) = setup_app().await;
    let jwt = login_admin(&app).await;
    let deadline = (Utc::now() + Duration::days(3)).to_rfc3339();

    let make_key = |app: Router, jwt: String, name: &'static str, scopes: Vec<&'static str>| async move {
        let resp = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/v1/api-keys")
                    .header(header::AUTHORIZATION, format!("Bearer {jwt}"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({ "name": name, "scopes": scopes }).to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::CREATED);
        json_body(resp).await["raw_key"]
            .as_str()
            .unwrap()
            .to_string()
    };

    let research_key = make_key(
        app.clone(),
        jwt.clone(),
        "research-only",
        vec!["research:read"],
    )
    .await;
    let orders_key = make_key(
        app.clone(),
        jwt.clone(),
        "orders-worker",
        vec!["orders:read", "orders:write"],
    )
    .await;
    let designer_key = make_key(
        app.clone(),
        jwt.clone(),
        "designer-worker",
        vec!["carousels:read", "carousels:write"],
    )
    .await;

    // 1. Create an order (triggers pending `order_quote` permission)
    let ob = "----AUDIT-ORD";
    let o_body = build_multipart(
        ob,
        &[
            ("client_name", "Dina Audit"),
            ("client_wa", "081299990001"),
            ("report_type", "pkl"),
            ("package_type", "paket_lengkap"),
            ("deadline_at", &deadline),
            ("raw_notes", "Catatan kegiatan audit sistem arsip harian."),
            ("guideline_text", "A4 margin 4-4-3-3 Times New Roman 12pt"),
        ],
        &[],
    );
    let o_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/orders")
                .header(header::AUTHORIZATION, format!("Bearer {jwt}"))
                .header(
                    header::CONTENT_TYPE,
                    format!("multipart/form-data; boundary={ob}"),
                )
                .body(Body::from(o_body))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(o_resp.status(), StatusCode::CREATED);
    let order_id = json_body(o_resp).await["id"].as_str().unwrap().to_string();

    // 2. Create a second order and transition it to `completed_acc`
    let o2_body = build_multipart(
        ob,
        &[
            ("client_name", "Eko Completed"),
            ("client_wa", "081299990002"),
            ("report_type", "kkn"),
            ("package_type", "paket_rapi"),
            ("deadline_at", &deadline),
            ("raw_notes", "Order sudah selesai."),
        ],
        &[],
    );
    let o2_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/orders")
                .header(header::AUTHORIZATION, format!("Bearer {jwt}"))
                .header(
                    header::CONTENT_TYPE,
                    format!("multipart/form-data; boundary={ob}"),
                )
                .body(Body::from(o2_body))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(o2_resp.status(), StatusCode::CREATED);
    let done_order_id = json_body(o2_resp).await["id"].as_str().unwrap().to_string();
    let tr_done = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/v1/orders/{done_order_id}/state"))
                .header(header::AUTHORIZATION, format!("Bearer {jwt}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({ "target_status": "completed_acc" }).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(tr_done.status(), StatusCode::OK);

    // `GET /api/v1/orders?status=active` excludes completed_acc
    let active_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/api/v1/orders?status=active")
                .header(header::AUTHORIZATION, format!("Bearer {jwt}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(active_resp.status(), StatusCode::OK);
    let active_items = json_body(active_resp).await["items"]
        .as_array()
        .unwrap()
        .clone();
    assert!(active_items.iter().any(|o| o["id"] == order_id));
    assert!(!active_items.iter().any(|o| o["id"] == done_order_id));

    // 3. Create an `in_review` carousel (triggers pending `carousel_publish` permission)
    let cb = "----AUDIT-CAR";
    let c_body = build_multipart(
        cb,
        &[("title", "Carousel Audit RBAC"), ("status", "in_review")],
        &[],
    );
    let c_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/carousels")
                .header(header::AUTHORIZATION, format!("Bearer {jwt}"))
                .header(
                    header::CONTENT_TYPE,
                    format!("multipart/form-data; boundary={cb}"),
                )
                .body(Body::from(c_body))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(c_resp.status(), StatusCode::CREATED);
    let carousel_id = json_body(c_resp).await["id"].as_str().unwrap().to_string();

    // 4. Cross-scope isolation: `research:read` key cannot see order_quote or carousel_publish
    let r_perms = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/api/v1/permissions?status=pending")
                .header(header::AUTHORIZATION, format!("Bearer {research_key}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(r_perms.status(), StatusCode::OK);
    let r_perms_json = json_body(r_perms).await;
    assert_eq!(r_perms_json["pending_count"], 0);
    assert_eq!(r_perms_json["items"].as_array().unwrap().len(), 0);

    // 5. RBAC 403 checks for non-admin API keys
    let ord_status_bypass = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PATCH")
                .uri(format!("/api/v1/orders/{order_id}"))
                .header(header::AUTHORIZATION, format!("Bearer {orders_key}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(json!({ "status": "quoted" }).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(ord_status_bypass.status(), StatusCode::FORBIDDEN);

    let car_status_bypass = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PATCH")
                .uri(format!("/api/v1/carousels/{carousel_id}"))
                .header(header::AUTHORIZATION, format!("Bearer {designer_key}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(json!({ "status": "ready" }).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(car_status_bypass.status(), StatusCode::FORBIDDEN);

    let note_spoof = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/workplace/notes")
                .header(header::AUTHORIZATION, format!("Bearer {research_key}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "content": "Fake exec note",
                        "author_role": "executive"
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(note_spoof.status(), StatusCode::FORBIDDEN);

    // 6. DELETE /api/v1/carousels/{id} removes orphaned pending permission_requests
    let admin_perms_before = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/api/v1/permissions?status=pending&gate_type=carousel_publish")
                .header(header::AUTHORIZATION, format!("Bearer {jwt}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(
        json_body(admin_perms_before).await["items"]
            .as_array()
            .unwrap()
            .len(),
        1
    );

    let del_c = app
        .clone()
        .oneshot(
            Request::builder()
                .method("DELETE")
                .uri(format!("/api/v1/carousels/{carousel_id}"))
                .header(header::AUTHORIZATION, format!("Bearer {jwt}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(del_c.status(), StatusCode::NO_CONTENT);

    let admin_perms_after = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/api/v1/permissions?status=pending&gate_type=carousel_publish")
                .header(header::AUTHORIZATION, format!("Bearer {jwt}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(
        json_body(admin_perms_after).await["items"]
            .as_array()
            .unwrap()
            .len(),
        0
    );

    // 7. `javascript:` preview_urls rejected with 400 Bad Request on worker QA stage
    let to_draft = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/v1/orders/{order_id}/state"))
                .header(header::AUTHORIZATION, format!("Bearer {jwt}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({ "target_status": "drafting" }).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(to_draft.status(), StatusCode::OK);

    let fake_docx = b"PK\x03\x04minimal-docx-zip-header".to_vec();
    let db = "----AUDIT-DOCX";
    let d_body = build_multipart(
        db,
        &[],
        &[(
            "docx",
            "laporan.docx",
            "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
            fake_docx,
        )],
    );
    let up_docx = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/v1/orders/{order_id}/docx"))
                .header(header::AUTHORIZATION, format!("Bearer {jwt}"))
                .header(
                    header::CONTENT_TYPE,
                    format!("multipart/form-data; boundary={db}"),
                )
                .body(Body::from(d_body))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(up_docx.status(), StatusCode::OK);

    let bad_qa = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/v1/orders/{order_id}/worker/qa"))
                .header(header::AUTHORIZATION, format!("Bearer {orders_key}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "stage": "qa",
                        "preview_urls": ["javascript:alert(1)"],
                        "qa_report": {
                            "score": 88,
                            "passed": true,
                            "summary": "OK",
                            "typos": [],
                            "term_consistency": [],
                            "chapter_completeness": [],
                            "confirmation_markers": [],
                            "checklist": []
                        }
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(bad_qa.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn test_revised_order_followup_missing_from_revision_log_and_dynamic_resolution() {
    let (app, _tmp) = setup_app().await;
    let jwt = login_admin(&app).await;
    let deadline = (Utc::now() + Duration::days(5)).to_rfc3339();

    let mp = build_multipart(
        "REVMISSINGBOUND",
        &[
            ("client_name", "Nadia"),
            ("client_wa", "081299990000"),
            ("report_type", "pkl"),
            ("package_type", "paket_lengkap"),
            ("deadline_at", &deadline),
            ("raw_notes", "Kegiatan workshop instalasi jaringan dasar."),
            (
                "guideline_text",
                "Kertas A4 margin 4-4-3-3 Times New Roman 12pt spasi 1.5",
            ),
        ],
        &[],
    );
    let created = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/orders")
                .header(header::AUTHORIZATION, format!("Bearer {jwt}"))
                .header(
                    header::CONTENT_TYPE,
                    "multipart/form-data; boundary=REVMISSINGBOUND",
                )
                .body(Body::from(mp))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(created.status(), StatusCode::CREATED);
    let order = json_body(created).await;
    let order_id = order["id"].as_str().unwrap().to_string();

    // Advance straight to drafting so we can upload docx + submit worker QA
    let to_draft = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/v1/orders/{order_id}/state"))
                .header(header::AUTHORIZATION, format!("Bearer {jwt}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({ "target_status": "drafting" }).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(to_draft.status(), StatusCode::OK);

    // Upload docx #1
    let fake_docx_1 = b"PK\x03\x04rev1-docx-content".to_vec();
    let d1 = build_multipart(
        "REVDOCX1",
        &[],
        &[(
            "docx",
            "laporan_v1.docx",
            "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
            fake_docx_1,
        )],
    );
    let up1 = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/v1/orders/{order_id}/docx"))
                .header(header::AUTHORIZATION, format!("Bearer {jwt}"))
                .header(
                    header::CONTENT_TYPE,
                    "multipart/form-data; boundary=REVDOCX1",
                )
                .body(Body::from(d1))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(up1.status(), StatusCode::OK);

    // Submit QA #1 (creates Rev #1 with 3 confirmation markers)
    let qa_payload = json!({
        "build_version": "v1",
        "qa_report": {
            "score": 76,
            "passed": true,
            "typos": [],
            "term_consistency": [],
            "chapter_completeness": [],
            "confirmation_markers": [
                {
                    "location": "BAB III",
                    "issue": "[PERLU KONFIRMASI KLIEN: Jumlah peserta workshop]",
                    "suggestion": "Lengkapi angka peserta"
                },
                {
                    "location": "Lampiran",
                    "issue": "[PERLU KONFIRMASI KLIEN: Foto dokumentasi kegiatan]",
                    "suggestion": "Unggah foto kegiatan"
                },
                {
                    "location": "BAB II",
                    "issue": "[PERLU KONFIRMASI KLIEN: Alamat lengkap instansi]",
                    "suggestion": "Isi alamat lengkap"
                }
            ],
            "checklist": [],
            "summary": "3 marker perlu dilengkapi"
        }
    });
    let qa_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/v1/orders/{order_id}/worker/qa"))
                .header(header::AUTHORIZATION, format!("Bearer {jwt}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(qa_payload.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(qa_resp.status(), StatusCode::OK);

    // Upload docx #2 (replaces docx #1 and clears live qa_report to null) & roll back to drafting
    let fake_docx_2 = b"PK\x03\x04rev2-docx-content".to_vec();
    let d2 = build_multipart(
        "REVDOCX2",
        &[],
        &[(
            "docx",
            "laporan_v2.docx",
            "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
            fake_docx_2,
        )],
    );
    let up2 = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/v1/orders/{order_id}/docx"))
                .header(header::AUTHORIZATION, format!("Bearer {jwt}"))
                .header(
                    header::CONTENT_TYPE,
                    "multipart/form-data; boundary=REVDOCX2",
                )
                .body(Body::from(d2))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(up2.status(), StatusCode::OK);

    let rollback = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/v1/orders/{order_id}/state"))
                .header(header::AUTHORIZATION, format!("Bearer {jwt}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({ "target_status": "drafting", "reason": "Revisi data dari klien" })
                        .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(rollback.status(), StatusCode::OK);

    // GET order detail: live qa_report is null, so followup_missing must pull from Rev #1!
    let get_after_rev = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri(format!("/api/v1/orders/{order_id}"))
                .header(header::AUTHORIZATION, format!("Bearer {jwt}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(get_after_rev.status(), StatusCode::OK);
    let detail = json_body(get_after_rev).await;
    assert!(detail["qa_report"].is_null());
    let fm = &detail["followup_missing"];
    assert_eq!(fm["source_mode"], "revision_log");
    assert_eq!(fm["source_revision_number"], 1);
    assert_eq!(fm["pending_count"], 3);
    let wa1 = fm["wa_followup_text"].as_str().unwrap();
    assert!(wa1.contains("Jumlah peserta workshop"));
    assert!(wa1.contains("Foto dokumentasi kegiatan"));
    assert!(wa1.contains("Alamat lengkap instansi"));
    assert!(!wa1.contains("GAS"));
    assert!(!wa1.contains("Estimasi biaya"));

    // Upload 1 client photo
    let png_1x1: Vec<u8> = vec![
        0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44,
        0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F,
        0x15, 0xC4, 0x89, 0x00, 0x00, 0x00, 0x0A, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0x00,
        0x01, 0x00, 0x00, 0x05, 0x00, 0x01, 0x0D, 0x0A, 0x2D, 0xB4, 0x00, 0x00, 0x00, 0x00, 0x49,
        0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
    ];
    let photo_mp = build_multipart(
        "REVPHOTO1",
        &[],
        &[("photo", "workshop.png", "image/png", png_1x1)],
    );
    let add_photo = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/v1/orders/{order_id}/files"))
                .header(header::AUTHORIZATION, format!("Bearer {jwt}"))
                .header(
                    header::CONTENT_TYPE,
                    "multipart/form-data; boundary=REVPHOTO1",
                )
                .body(Body::from(photo_mp))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(add_photo.status(), StatusCode::OK);

    // Update raw_notes with workshop participant count
    let patch_notes = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PATCH")
                .uri(format!("/api/v1/orders/{order_id}"))
                .header(header::AUTHORIZATION, format!("Bearer {jwt}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "raw_notes": "Kegiatan workshop instalasi jaringan dasar.\nJumlah peserta workshop: 90 orang."
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(patch_notes.status(), StatusCode::OK);
    let updated_detail = json_body(patch_notes).await;
    let fm2 = &updated_detail["followup_missing"];
    assert_eq!(fm2["pending_count"], 1, "followup_missing={fm2}");
    assert_eq!(fm2["resolved_count"], 2, "followup_missing={fm2}");
    let wa2 = fm2["wa_followup_text"].as_str().unwrap();
    assert!(wa2.contains("Alamat lengkap instansi"));
    assert!(!wa2.contains("Foto dokumentasi kegiatan"));
    assert!(!wa2.contains("Jumlah peserta workshop"));
}
