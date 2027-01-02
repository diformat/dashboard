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
    scout::SCOUT_NOTES_START,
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
    let db_path = tmp.path().join("scout_test.db");
    let uploads_dir = tmp.path().join("uploads");

    let config = Arc::new(Config {
        host: "127.0.0.1".to_string(),
        port: 8080,
        database_url: format!("sqlite://{}", db_path.display()),
        jwt_secret: "test-secret-that-is-longer-than-32-bytes-scout".to_string(),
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
async fn test_scout_end_to_end_scopes_ssrf_claim_apply_and_workplace() {
    let (app, _tmp) = setup_app().await;
    let jwt = login_admin(&app).await;

    // 1. Create scoped API keys for Workers, Scout, and Designer
    let workers_key = create_api_key(
        &app,
        &jwt,
        "workers-agent",
        &["orders:read", "orders:write"],
    )
    .await;
    let scout_key = create_api_key(&app, &jwt, "scout-agent", &["scout:read", "scout:write"]).await;
    let designer_key = create_api_key(&app, &jwt, "designer-agent", &["carousels:read"]).await;

    // 2. Scope isolation checks
    let designer_list_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/api/v1/scout/requests")
                .header(header::AUTHORIZATION, format!("Bearer {designer_key}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(designer_list_resp.status(), StatusCode::FORBIDDEN);

    let workers_claim_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/scout/requests/claim-next")
                .header(header::AUTHORIZATION, format!("Bearer {workers_key}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(workers_claim_resp.status(), StatusCode::FORBIDDEN);

    // 3. Workers creates a PKL order mentioning a company without profile/address/vision/structure
    let deadline = (Utc::now() + Duration::days(6)).to_rfc3339();
    let create_mp = build_multipart(
        "SCOUTORD",
        &[
            ("client_name", "Rina Kartika"),
            ("client_wa", "081234567890"),
            ("report_type", "pkl"),
            ("package_type", "paket_lengkap"),
            ("deadline_at", &deadline),
            (
                "raw_notes",
                "Magang PKL di PT Nusantara Energi Mandiri selama 3 bulan membantu jaringan komputer.",
            ),
            (
                "guideline_text",
                "A4, margin 4-4-3-3 cm, Times New Roman 12pt.",
            ),
        ],
    );
    let create_order_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/orders")
                .header(header::AUTHORIZATION, format!("Bearer {workers_key}"))
                .header(
                    header::CONTENT_TYPE,
                    "multipart/form-data; boundary=SCOUTORD",
                )
                .body(Body::from(create_mp))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(create_order_resp.status(), StatusCode::CREATED);
    let order_id = json_body(create_order_resp).await["id"]
        .as_str()
        .unwrap()
        .to_string();

    // Run Agent 1 extract-quote so missing company profile/address is tracked in followup_missing
    let extract_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/v1/orders/{order_id}/agents/extract-quote"))
                .header(header::AUTHORIZATION, format!("Bearer {workers_key}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(extract_resp.status(), StatusCode::OK);
    let extracted_order = json_body(extract_resp).await;
    let initial_missing = extracted_order["followup_missing"]["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| {
            item["label"]
                .as_str()
                .unwrap_or("")
                .to_lowercase()
                .contains("instansi")
        })
        .cloned()
        .expect("expected pending company/institution missing item in followup_missing");
    assert_eq!(initial_missing["resolved"], false);
    let initial_resolved_count = extracted_order["followup_missing"]["resolved_count"]
        .as_u64()
        .unwrap();

    // 4. SSRF protection blocks link-local metadata IP
    let ssrf_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/v1/orders/{order_id}/scout-company"))
                .header(header::AUTHORIZATION, format!("Bearer {workers_key}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "company_name": "PT Nusantara Energi Mandiri",
                        "company_url": "http://169.254.169.254/latest/meta-data"
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(ssrf_resp.status(), StatusCode::BAD_REQUEST);

    // 5. Workers requests company scrape (omitting company_name to verify auto-inference from raw_notes)
    let scout_create_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/v1/orders/{order_id}/scout-company"))
                .header(header::AUTHORIZATION, format!("Bearer {workers_key}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "location_hint": "Bandung, Jawa Barat",
                        "focus_fields": ["Alamat", "Profil / Sejarah", "Visi & Misi", "Struktur Organisasi"],
                        "priority": "urgent"
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(scout_create_resp.status(), StatusCode::CREATED);
    let created_scout = json_body(scout_create_resp).await;
    let scout_id = created_scout["id"].as_str().unwrap().to_string();
    assert_eq!(created_scout["status"], "pending");
    assert_eq!(created_scout["company_name"], "PT Nusantara Energi Mandiri");
    assert_eq!(created_scout["order_id"], order_id);

    // Verify it appears directly on GET /api/v1/orders/{id}
    let order_before_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri(format!("/api/v1/orders/{order_id}"))
                .header(header::AUTHORIZATION, format!("Bearer {workers_key}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(order_before_resp.status(), StatusCode::OK);
    let order_before = json_body(order_before_resp).await;
    assert_eq!(order_before["scout_requests"].as_array().unwrap().len(), 1);
    assert_eq!(order_before["scout_requests"][0]["id"], scout_id);

    // 6. Scout Agent atomically claims next request
    let claim_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/scout/requests/claim-next")
                .header(header::AUTHORIZATION, format!("Bearer {scout_key}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(json!({ "lease_seconds": 300 }).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(claim_resp.status(), StatusCode::OK);
    let claimed = json_body(claim_resp).await;
    assert_eq!(claimed["id"], scout_id);
    assert_eq!(claimed["status"], "in_progress");

    // Second claim-next finds empty queue -> 204 No Content
    let claim_empty_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/scout/requests/claim-next")
                .header(header::AUTHORIZATION, format!("Bearer {scout_key}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(claim_empty_resp.status(), StatusCode::NO_CONTENT);

    // Scout submits structured CompanyProfileDto
    let submit_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/v1/scout/requests/{scout_id}/submit"))
                .header(header::AUTHORIZATION, format!("Bearer {scout_key}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "result_profile": {
                            "official_name": "PT Nusantara Energi Mandiri",
                            "industry": "Energi & Infrastruktur Jaringan",
                            "address": "Jl. Asia Afrika No. 88, Bandung, Jawa Barat",
                            "city": "Bandung",
                            "website": "https://nusantara-energi.example.com",
                            "founded_year": "2014",
                            "overview": "Perusahaan layanan infrastruktur energi dan jaringan komunikasi industri di Jawa Barat.",
                            "vision": "Menjadi mitra energi dan jaringan terpercaya di Indonesia.",
                            "mission": ["Menyediakan infrastruktur jaringan andal.", "Mendorong efisiensi energi industri."],
                            "products_services": ["Integrasi Jaringan", "Pemeliharaan Infrastruktur"],
                            "org_structure": "Direktur Utama, Divisi Operasional, Divisi IT & Jaringan, Divisi Keuangan.",
                            "additional_facts": []
                        },
                        "sources": [
                            {
                                "title": "Situs Resmi PT Nusantara Energi Mandiri",
                                "url": "https://nusantara-energi.example.com/tentang",
                                "snippet": "Profil dan visi misi resmi perusahaan."
                            }
                        ],
                        "scrape_method": "external_agent",
                        "llm_used": true
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(submit_resp.status(), StatusCode::OK);
    let submitted = json_body(submit_resp).await;
    assert_eq!(submitted["status"], "completed");
    assert!(submitted["completed_at"].as_str().is_some());

    // 7. No Inbox Permission blocker created for Scout
    let perms_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/api/v1/permissions")
                .header(header::AUTHORIZATION, format!("Bearer {jwt}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(perms_resp.status(), StatusCode::OK);
    let perms = json_body(perms_resp).await;
    let scout_perms = perms["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|p| {
            p["gate_type"]
                .as_str()
                .unwrap_or("")
                .to_lowercase()
                .contains("scout")
        })
        .count();
    assert_eq!(scout_perms, 0);

    // Workers reads completed result directly via order scout-requests endpoint
    let order_scout_list = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri(format!("/api/v1/orders/{order_id}/scout-requests"))
                .header(header::AUTHORIZATION, format!("Bearer {workers_key}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(order_scout_list.status(), StatusCode::OK);
    let order_scouts = json_body(order_scout_list).await;
    assert_eq!(order_scouts["total"], 1);
    assert_eq!(order_scouts["items"][0]["status"], "completed");
    assert_eq!(
        order_scouts["items"][0]["result_profile"]["address"],
        "Jl. Asia Afrika No. 88, Bandung, Jawa Barat"
    );

    // scout_key without orders:write cannot apply directly to order
    let scout_apply_forbidden = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/v1/scout/requests/{scout_id}/apply-to-order"))
                .header(header::AUTHORIZATION, format!("Bearer {scout_key}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(scout_apply_forbidden.status(), StatusCode::FORBIDDEN);

    // Workers applies Scout result to order Source of Truth
    let apply_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/v1/scout/requests/{scout_id}/apply-to-order"))
                .header(header::AUTHORIZATION, format!("Bearer {workers_key}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(apply_resp.status(), StatusCode::OK);
    let applied = json_body(apply_resp).await;
    let raw_notes = applied["order"]["raw_notes"].as_str().unwrap();
    assert!(raw_notes.contains(SCOUT_NOTES_START));
    assert!(raw_notes.contains("Jl. Asia Afrika No. 88, Bandung, Jawa Barat"));
    assert!(applied["request"]["applied_to_order_at"].as_str().is_some());

    // followup_missing dynamically resolves the company profile/address item
    let updated_resolved_count = applied["order"]["followup_missing"]["resolved_count"]
        .as_u64()
        .unwrap();
    assert!(
        updated_resolved_count > initial_resolved_count,
        "expected resolved_count to rise after applying Scout intel (before={initial_resolved_count}, after={updated_resolved_count})"
    );
    let updated_item = applied["order"]["followup_missing"]["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| {
            item["label"]
                .as_str()
                .unwrap_or("")
                .to_lowercase()
                .contains("instansi")
        })
        .expect("expected company/institution item in followup_missing");
    assert_eq!(updated_item["resolved"], true);

    // Re-applying is idempotent (exactly one Scout block in raw_notes)
    let reapply_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/v1/scout/requests/{scout_id}/apply-to-order"))
                .header(header::AUTHORIZATION, format!("Bearer {workers_key}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(reapply_resp.status(), StatusCode::OK);
    let reapplied = json_body(reapply_resp).await;
    let notes_after = reapplied["order"]["raw_notes"].as_str().unwrap();
    assert_eq!(notes_after.matches(SCOUT_NOTES_START).count(), 1);

    // 8. Workplace Note Board accepts explicit author_role "scout" and auto-infers "scout"
    let admin_note_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/workplace/notes")
                .header(header::AUTHORIZATION, format!("Bearer {jwt}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "content": "Prioritaskan scraping profil perusahaan klien PKL minggu ini.",
                        "author_role": "scout",
                        "color": "blue"
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(admin_note_resp.status(), StatusCode::CREATED);
    assert_eq!(json_body(admin_note_resp).await["author_role"], "scout");

    let scout_note_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/workplace/notes")
                .header(header::AUTHORIZATION, format!("Bearer {scout_key}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "content": "Antrean scraping PT Nusantara Energi Mandiri sudah selesai."
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(scout_note_resp.status(), StatusCode::CREATED);
    assert_eq!(json_body(scout_note_resp).await["author_role"], "scout");
}
