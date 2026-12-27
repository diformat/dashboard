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
