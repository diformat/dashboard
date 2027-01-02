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

async fn setup_app() -> (Router, tempfile::TempDir) {
    let tmp = tempfile::tempdir().unwrap();
    let db_path = tmp.path().join("pricing_intake_test.db");
    let uploads_dir = tmp.path().join("uploads");

    let config = Arc::new(Config {
        host: "127.0.0.1".to_string(),
        port: 8080,
        database_url: format!("sqlite://{}", db_path.display()),
        jwt_secret: "test-secret-that-is-longer-than-32-bytes-pricing".to_string(),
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
        public_intake_rate_limit_per_hour: 10,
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

async fn create_api_key(app: &Router, jwt: &str, name: &str, scopes: &[&str]) -> String {
    let resp = app
        .clone()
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
}

#[tokio::test]
async fn test_custom_pricing_intake_fields_order_tweak_and_flywheel_scrub() {
    let (app, _tmp) = setup_app().await;
    let jwt = login_admin(&app).await;
    let worker_key = create_api_key(
        &app,
        &jwt,
        "worker-pricing-test",
        &["orders:read", "orders:write"],
    )
    .await;

    // 1. Public pricing returns defaults initially
    let pub_default_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/api/v1/public/pricing")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(pub_default_resp.status(), StatusCode::OK);
    let pub_default = json_body(pub_default_resp).await;
    assert_eq!(pub_default["paket_rapi_base_idr"], 45_000);
    assert_eq!(pub_default["paket_lengkap_base_idr"], 120_000);

    // 2. Non-admin API key can read pricing config, but cannot mutate it
    let key_get_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/api/v1/orders/pricing-config")
                .header(header::AUTHORIZATION, format!("Bearer {worker_key}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(key_get_resp.status(), StatusCode::OK);

    let key_put_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PUT")
                .uri("/api/v1/orders/pricing-config")
                .header(header::AUTHORIZATION, format!("Bearer {worker_key}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({ "paket_rapi_base_idr": 99_000 }).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(key_put_resp.status(), StatusCode::FORBIDDEN);

    // 3. Admin updates global pricing config
    let admin_put_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PUT")
                .uri("/api/v1/orders/pricing-config")
                .header(header::AUTHORIZATION, format!("Bearer {jwt}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "paket_rapi_base_idr": 65_000,
                        "paket_lengkap_base_idr": 150_000,
                        "express_multiplier": 0.40
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(admin_put_resp.status(), StatusCode::OK);
    let updated_cfg = json_body(admin_put_resp).await;
    assert_eq!(updated_cfg["is_custom"], true);
    assert_eq!(updated_cfg["paket_rapi_base_idr"], 65_000);
    assert_eq!(updated_cfg["paket_lengkap_base_idr"], 150_000);

    // Public pricing endpoint reflects updated config
    let pub_updated_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/api/v1/public/pricing")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(pub_updated_resp.status(), StatusCode::OK);
    let pub_updated = json_body(pub_updated_resp).await;
    assert_eq!(pub_updated["paket_rapi_base_idr"], 65_000);
    assert_eq!(pub_updated["paket_lengkap_base_idr"], 150_000);

    // 4. Public intake submits major + institution_name and gets custom base price
    let deadline = (Utc::now() + Duration::days(5)).to_rfc3339();
    let mp = build_multipart(
        "INTAKEFIELDS",
        &[
            ("client_name", "Dina Maharani"),
            ("client_wa", "081299998888"),
            ("major", "Teknik Informatika"),
            ("institution_name", "Politeknik Negeri Bandung"),
            ("report_type", "pkl"),
            ("package_type", "paket_lengkap"),
            ("deadline_at", &deadline),
            (
                "raw_notes",
                "Kegiatan PKL mahasiswa Politeknik Negeri Bandung menyusun sistem inventaris berbasis web.",
            ),
            (
                "guideline_text",
                "A4 margin 4-4-3-3 Times New Roman 12pt spasi 1.5.",
            ),
        ],
    );
    let create_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/public/orders")
                .header(
                    header::CONTENT_TYPE,
                    "multipart/form-data; boundary=INTAKEFIELDS",
                )
                .body(Body::from(mp))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(create_resp.status(), StatusCode::CREATED);
    let created_pub = json_body(create_resp).await;
    let order_code = created_pub["order_code"].as_str().unwrap().to_string();

    // 5. Admin lists orders filtering by institution_name and major
    let search_inst_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/api/v1/orders?q=Politeknik")
                .header(header::AUTHORIZATION, format!("Bearer {jwt}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(search_inst_resp.status(), StatusCode::OK);
    let search_inst = json_body(search_inst_resp).await;
    assert_eq!(search_inst["total"], 1);
    let order_item = &search_inst["items"][0];
    let order_id = order_item["id"].as_str().unwrap().to_string();
    assert_eq!(order_item["order_code"], order_code);
    assert_eq!(order_item["major"], "Teknik Informatika");
    assert_eq!(order_item["institution_name"], "Politeknik Negeri Bandung");
    assert_eq!(order_item["quote_estimate"]["base_price_idr"], 150_000);

    let search_major_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/api/v1/orders?q=Informatika")
                .header(header::AUTHORIZATION, format!("Bearer {jwt}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(search_major_resp.status(), StatusCode::OK);
    assert_eq!(json_body(search_major_resp).await["total"], 1);

    // 6. Admin tweaks per-order quote with a discount row and syncs WA draft + pending permission
    let tweaked_quote = json!({
        "base_price_idr": 150_000,
        "estimated_pages": 24,
        "urgency_level": "reguler",
        "urgency_multiplier": 0.0,
        "urgency_fee_idr": 0,
        "complexity_fee_idr": 15_000,
        "total_price_idr": 140_000,
        "breakdown": [
            { "label": "Paket Lengkap — Laporan PKL", "amount_idr": 150_000 },
            { "label": "Kompleksitas (~24 halaman, 5 BAB)", "amount_idr": 15_000 },
            { "label": "Diskon Mahasiswa", "amount_idr": -25_000 }
        ],
        "rationale": "Diskon promo kampus rekanan."
    });
    let patch_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PATCH")
                .uri(format!("/api/v1/orders/{order_id}"))
                .header(header::AUTHORIZATION, format!("Bearer {jwt}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "quote_estimate": tweaked_quote,
                        "sync_wa_reply_draft": true
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(patch_resp.status(), StatusCode::OK);
    let patched = json_body(patch_resp).await;
    assert_eq!(patched["quote_estimate"]["total_price_idr"], 140_000);
    assert!(patched["wa_reply_draft"]
        .as_str()
        .unwrap_or("")
        .contains("140.000"));
    assert!(patched["activities"]
        .as_array()
        .unwrap()
        .iter()
        .any(|a| a["action"] == "quote_updated"));

    // Pending Inbox Permission order_quote summary synced to 140000
    let perms_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/api/v1/permissions?status=pending")
                .header(header::AUTHORIZATION, format!("Bearer {jwt}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(perms_resp.status(), StatusCode::OK);
    let perms = json_body(perms_resp).await;
    let quote_perm = perms["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["entity_id"] == order_id && p["gate_type"] == "order_quote")
        .expect("expected pending order_quote permission");
    assert!(quote_perm["summary"]
        .as_str()
        .unwrap_or("")
        .contains("140000"));

    // 7. Transition to completed_acc & verify flywheel scrubs institution_name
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

    let flywheel_resp = app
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
    assert_eq!(flywheel_resp.status(), StatusCode::CREATED);
    let idea = json_body(flywheel_resp).await;
    assert_eq!(idea["anonymization_report"]["pii_verified_clean"], true);
    let idea_blob = serde_json::to_string(&idea).unwrap().to_lowercase();
    assert!(
        !idea_blob.contains("politeknik negeri bandung"),
        "expected institution_name to be scrubbed from flywheel idea: {idea_blob}"
    );

    // 8. Admin resets global pricing to defaults
    let reset_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PUT")
                .uri("/api/v1/orders/pricing-config")
                .header(header::AUTHORIZATION, format!("Bearer {jwt}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(json!({ "reset_to_default": true }).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(reset_resp.status(), StatusCode::OK);
    let reset_cfg = json_body(reset_resp).await;
    assert_eq!(reset_cfg["is_custom"], false);
    assert_eq!(reset_cfg["paket_rapi_base_idr"], 45_000);
    assert_eq!(reset_cfg["paket_lengkap_base_idr"], 120_000);
}

fn append_file_part(
    body: &mut Vec<u8>,
    boundary: &str,
    field_name: &str,
    filename: &str,
    content_type: &str,
    bytes: &[u8],
) {
    body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
    body.extend_from_slice(
        format!(
            "Content-Disposition: form-data; name=\"{field_name}\"; filename=\"{filename}\"\r\n\
             Content-Type: {content_type}\r\n\r\n"
        )
        .as_bytes(),
    );
    body.extend_from_slice(bytes);
    body.extend_from_slice(b"\r\n");
}

#[tokio::test]
async fn test_order_per_kind_file_limits_and_scanned_docs() {
    let (app, _tmp) = setup_app().await;
    let jwt = login_admin(&app).await;

    let min_png: &[u8] = &[
        0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44,
        0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F,
        0x15, 0xC4, 0x89, 0x00, 0x00, 0x00, 0x0A, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0x00,
        0x01, 0x00, 0x00, 0x05, 0x00, 0x01, 0x0D, 0x0A, 0x2D, 0xB4, 0x00, 0x00, 0x00, 0x00, 0x49,
        0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
    ];
    let min_pdf: &[u8] = b"%PDF-1.4\n1 0 obj<<>>endobj\ntrailer<<>>\n%%EOF\n";
    let deadline = (Utc::now() + Duration::days(5)).to_rfc3339();

    // 1. Create order at exact max capacity per category (15 scanned_doc + 10 photo + 3 raw_docx + 3 guideline = 31 files)
    let boundary = "PERKINDLIMITS";
    let mut mp = Vec::new();
    for (k, v) in [
        ("client_name", "Raka Pratama"),
        ("client_wa", "081234567890"),
        ("report_type", "pkl"),
        ("package_type", "paket_lengkap"),
        ("deadline_at", deadline.as_str()),
        ("raw_notes", "Uji batas upload per kategori file."),
        ("guideline_text", "A4 margin 4-4-3-3."),
    ] {
        mp.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
        mp.extend_from_slice(
            format!("Content-Disposition: form-data; name=\"{k}\"\r\n\r\n{v}\r\n").as_bytes(),
        );
    }
    for i in 1..=15 {
        append_file_part(
            &mut mp,
            boundary,
            "scanned_doc",
            &format!("scan-{i}.pdf"),
            "application/pdf",
            min_pdf,
        );
    }
    for i in 1..=10 {
        append_file_part(
            &mut mp,
            boundary,
            "photos",
            &format!("foto-{i}.png"),
            "image/png",
            min_png,
        );
    }
    for i in 1..=3 {
        append_file_part(
            &mut mp,
            boundary,
            "raw_docx",
            &format!("draft-{i}.txt"),
            "text/plain",
            b"Draft laporan PKL",
        );
    }
    for i in 1..=3 {
        append_file_part(
            &mut mp,
            boundary,
            "guideline",
            &format!("panduan-{i}.txt"),
            "text/plain",
            b"Panduan margin 4-4-3-3",
        );
    }
    mp.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());

    let create_resp = app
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
                .body(Body::from(mp))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(create_resp.status(), StatusCode::CREATED);
    let created = json_body(create_resp).await;
    let order_id = created["id"].as_str().unwrap().to_string();
    let files = created["files"].as_array().unwrap();
    assert_eq!(files.len(), 31);
    assert_eq!(
        files
            .iter()
            .filter(|f| f["file_kind"] == "scanned_doc")
            .count(),
        15
    );
    assert_eq!(
        files.iter().filter(|f| f["file_kind"] == "photo").count(),
        10
    );
    assert_eq!(
        files
            .iter()
            .filter(|f| f["file_kind"] == "raw_docx")
            .count(),
        3
    );
    assert_eq!(
        files
            .iter()
            .filter(|f| f["file_kind"] == "guideline")
            .count(),
        3
    );

    let scan_file_id = files
        .iter()
        .find(|f| f["file_kind"] == "scanned_doc")
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();

    // 2. Adding one extra file over limit for each category returns 400 mentioning that category's limit
    let cases: [(&str, &str, &str, &[u8], &str); 4] = [
        (
            "scanned_doc",
            "scan-16.pdf",
            "application/pdf",
            min_pdf,
            "15",
        ),
        ("photo", "foto-11.png", "image/png", min_png, "10"),
        ("raw_docx", "draft-4.txt", "text/plain", b"Draft 4", "3"),
        (
            "guideline",
            "panduan-4.txt",
            "text/plain",
            b"Panduan 4",
            "3",
        ),
    ];
    for (field, filename, ctype, bytes, expected_limit) in cases {
        let mut body = Vec::new();
        append_file_part(&mut body, "OVERLIMIT", field, filename, ctype, bytes);
        body.extend_from_slice(b"--OVERLIMIT--\r\n");

        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/api/v1/orders/{order_id}/files"))
                    .header(header::AUTHORIZATION, format!("Bearer {jwt}"))
                    .header(
                        header::CONTENT_TYPE,
                        "multipart/form-data; boundary=OVERLIMIT",
                    )
                    .body(Body::from(body))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::BAD_REQUEST, "field={field}");
        let err_json = json_body(resp).await;
        let msg = err_json["error"]["message"].as_str().unwrap_or("");
        assert!(
            msg.contains(expected_limit),
            "expected limit {expected_limit} in error for {field}, got: {msg}"
        );
    }

    // 3. Replacing an existing scanned_doc stays at 15 -> 200 OK
    let mut replace_same = Vec::new();
    append_file_part(
        &mut replace_same,
        "REPLACESAME",
        "file",
        "scan-1-baru.pdf",
        "application/pdf",
        min_pdf,
    );
    replace_same.extend_from_slice(b"--REPLACESAME--\r\n");
    let replace_same_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PUT")
                .uri(format!("/api/v1/orders/{order_id}/files/{scan_file_id}"))
                .header(header::AUTHORIZATION, format!("Bearer {jwt}"))
                .header(
                    header::CONTENT_TYPE,
                    "multipart/form-data; boundary=REPLACESAME",
                )
                .body(Body::from(replace_same))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(replace_same_resp.status(), StatusCode::OK);

    // 4. Replacing a scanned_doc while reclassifying to photo (already at 10) -> 400 mentioning 10
    let mut replace_cross = Vec::new();
    replace_cross.extend_from_slice(
        b"--REPLACECROSS\r\nContent-Disposition: form-data; name=\"file_kind\"\r\n\r\nphoto\r\n",
    );
    append_file_part(
        &mut replace_cross,
        "REPLACECROSS",
        "file",
        "jadi-foto.png",
        "image/png",
        min_png,
    );
    replace_cross.extend_from_slice(b"--REPLACECROSS--\r\n");
    let replace_cross_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PUT")
                .uri(format!("/api/v1/orders/{order_id}/files/{scan_file_id}"))
                .header(header::AUTHORIZATION, format!("Bearer {jwt}"))
                .header(
                    header::CONTENT_TYPE,
                    "multipart/form-data; boundary=REPLACECROSS",
                )
                .body(Body::from(replace_cross))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(replace_cross_resp.status(), StatusCode::BAD_REQUEST);
    let cross_err = json_body(replace_cross_resp).await;
    let cross_msg = cross_err["error"]["message"].as_str().unwrap_or("");
    assert!(
        cross_msg.contains("10"),
        "expected limit 10 in cross-kind replace error, got: {cross_msg}"
    );
}
