# diformat.id — Operations & Carousel Dashboard

Dashboard dan API backend terpadu untuk **operasional jasa penyusunan & formatting laporan (`Orders & Docs`: PKL, KKN, LPJ)**, persetujuan **Human-in-the-Loop (`Inbox Permission`)**, **Content Flywheel (`Research & Ide`)**, serta **Carousel Instagram Queue** `diformat.id`. Dibangun ringan agar nyaman berjalan di server gratis **Hack Club Nest** (2 GB RAM) dengan frontend statis di **Cloudflare Pages / Workers**, database **SQLite (WAL mode)**, dan penyimpanan objek di **Cloudflare R2**.

---

## Gambaran Arsitektur & Alur Kerja

```text
  Klien Publik (/order)          Agent Generator / Publisher
        │ multipart intake             │ Bearer dfmt_live_...
        ▼                              ▼
┌────────────────────────────────────────────────────────────────┐
│   Backend API — Rust + Axum (Hack Club Nest)                   │
│   • Instagram Unified Login (Meta 2026): OAuth config_id,      │
│     SUAT AES-256-GCM, /assigned_instagram_accounts, Direct     │
│     Publish (graph.facebook.com/v27.0) + Webhooks/Callbacks    │
│   • Orders & Docs: Agent 1 (Guideline/Quote), Agent 2          │
│     (Outline + pure-Rust OOXML .docx), Agent 3 (QA Reviewer)   │
│   • Content Flywheel: PII Scrubber (100% Anonim) → Research    │
│   • Unified Inbox Permission (5 approval gates)                │
│   • Carousel Queue + Magic bytes PNG/JPG/WebP                  │
│   • SQLite (WAL) + Pluggable Local / Cloudflare R2 (SigV4)     │
│   • OpenAPI 3.1 (/openapi.json) & Scalar /docs                 │
└───────────▲────────────────────────────────▲───────────────────┘
            │ JWT Bearer (Admin)             │ Bearer API Key
            ▼                                ▼
  Dashboard Web (SvelteKit 5 SPA)     External AI Agents / Scheduler
  /orders · / · /research · /marketing · /integrations/instagram · /keys
```

### Status Pipeline Carousel
`draft` → `in_review` → `ready` → `publishing` → `published`

Status tambahan:
- **`failed`** — jika agent gagal memposting (pesan error tampil di dashboard dan bisa di-*Unlock / Retry*).
- **`archived`** — arsip konten tanpa menghapus file gambar dari Cloudflare R2.
- **Hard `DELETE`** — menghapus carousel dari SQLite sekaligus menghapus seluruh file slide-nya dari R2.

### Status Pipeline Orders & Document Production
`intake_pending` → `quoted` → `outline_approval` → `drafting` → `qa_review` → `ready_to_send` → `completed_acc`

> **Human-in-the-Loop (Inbox Permission):** Semua gerbang keputusan masuk ke **`Inbox Permission`** (`/inbox`) dalam satu antrean:
> 1. `order_quote` — hasil ekstraksi panduan & estimasi harga Agent 1.
> 2. `order_outline` — struktur BAB Agent 2 Tahap 1 (*endpoint `build-docx` ditolak `409 Conflict` sebelum di-Approve*).
> 3. `order_qa` — skor, checklist, typo, dan daftar `[PERLU KONFIRMASI KLIEN]` dari Agent 3.
> 4. `research_idea` — kartu ide manual maupun studi kasus anonim dari tombol Content Flywheel.
> 5. `carousel_publish` — carousel Instagram berstatus `in_review` sebelum masuk `ready`.
> 6. `marketing_weekly_report` — ringkasan kinerja mingguan, analisis data, & Note Singkat dari **Divisi Marketing**.

> **Tips keamanan lock:** Ketika agent memanggil `claim-next` atau `claim`, carousel dikunci selama **15 menit** (`CLAIM_LEASE_SECONDS=900`). Kalau agent crash di tengah jalan, lock akan otomatis *expired* sehingga bisa diambil ulang oleh agent berikutnya, atau bisa di-*Force Unlock* langsung oleh Admin dari dashboard.

---

## Fitur Utama

### Backend (`backend/` — Rust + Axum 0.8)
- **Divisi Marketing — Weekly Social Summary & LLM Insights (`/api/v1/marketing/*`)**:
  - Menggabungkan telemetri internal (`carousels`, `orders`, `research_ideas`), live insights Instagram Unified Login (best-effort), serta metrik manual lintas platform (reach, likes, comments, saves, shares, followers, DM).
  - Memanggil API LLM OpenAI-compatible (`LLM_BASE_URL` / `LLM_API_KEY` / `LLM_MODEL`) untuk menghasilkan **ringkasan eksekutif**, **poin analisis berdampak**, **rencana aksi minggu depan**, dan **Note Singkat** (otomatis *fallback* deterministik berbahasa Indonesia jika API key kosong).
  - Dilengkapi scheduler mingguan otomatis (`MARKETING_AUTO_WEEKLY_ENABLED`, default setiap Senin `01:00 UTC` / `08:00 WIB`) dan langsung mengirim notifikasi ke **Bell Popover** & **Inbox Permission** Eksekutif.
- **Instagram API with Unified Login (Meta 2026)**:
  - Mengikuti standar baru Meta (sejak Okt–Des 2026 *Instagram API with Instagram Login* ditutup untuk app baru): autentikasi via **Facebook Login for Business (`config_id`)** tanpa wajib Facebook Page, single-hop exchange ke **Business Integration System User Access Token (SUAT)**, dan seluruh request menuju `graph.facebook.com/v27.0`.
  - Token SUAT dienkripsi **AES-256-GCM** di SQLite (`instagram_connections`) dan tidak pernah dikirim ke browser.
  - Discovery multi-akun terpaginasi (`/me/assigned_instagram_accounts`), cek kuota `content_publishing_limit`, verifikasi profil, dan subscribe webhook per akun (`/{ig_id}/subscribed_apps`).
  - **Direct Carousel / Single-Image Publishing** (`POST /api/v1/carousels/{id}/publish-now`) dengan preflight JPEG/HTTPS/caption/slide-count, polling `status_code=FINISHED`, dukungan `alt_text`, dan penanganan error `190` (`reconnect_required`).
  - **Meta Webhooks & App Review Callbacks**: `GET/POST /api/v1/webhooks/meta` (verifikasi challenge & `X-Hub-Signature-256`), `POST /api/v1/webhooks/meta/deauthorize`, dan `POST /api/v1/webhooks/meta/data-deletion` + status lookup non-PII.
  - **Tetap 100% kompatibel** dengan alur agent eksternal (`claim-next`, `published`, `failed`).
- **Dual Bearer Authentication**:
  - **Admin Login (`POST /api/v1/auth/login`)**: password di-hash dengan **Argon2id**, menghasilkan JWT Bearer.
  - **Multi API Key untuk Agent**: format `dfmt_live_...`, disimpan sebagai hash **SHA-256** (nilai penuh hanya ditampilkan sekali saat dibuat), mendukung `last_used_at`, optional expiry, revoke, dan scope granular:
    - `carousels:read` — melihat daftar, filter, detail, dan statistik carousel.
    - `carousels:write` — membuat carousel, upload/reorder/hapus slide, edit metadata, dan delete.
    - `carousels:publish` — `claim-next`, `claim`, `release`, lapor `published` dan `failed`.
    - `orders:read` — melihat daftar order, detail, statistik, dan unduh file `.docx`.
    - `orders:write` — membuat/edit order, jalankan Agent 1–3, dan picu Content Flywheel.
    - `research:read` — membaca kartu ide `Research & Ide` serta daftar `Inbox Permission`.
    - `research:write` — membuat/edit/hapus kartu ide dan promote ke Draft Carousel.
    - `marketing:read` — membaca overview, arsip, dan detail laporan mingguan **Divisi Marketing**.
    - `marketing:write` — memicu generate laporan mingguan **Divisi Marketing** via API / cron eksternal.
- **Public Intake Terproteksi (`/api/v1/public/orders`)**: form klien tanpa login dengan *rate limiting* per IP (`PUBLIC_INTAKE_RATE_LIMIT_PER_HOUR`) serta pelacakan status non-PII lewat `order_code` (`GET /api/v1/public/orders/{order_code}`).
- **Agent 1–3 + Pure-Rust OOXML `.docx` Builder** *(bekerja baik dengan OpenAI-compatible LLM via `LLM_*` maupun fallback deterministik saat API key kosong)*:
  - **Agent 1**: mengekstrak `margin_cm`, `paper_size`, `font_family`, `font_size`, `line_spacing`, `roman_sections[]`, `arabic_start_chapter`, `required_chapters[]`, `missing_materials[]`, estimasi harga IDR, dan draft balasan WA ramah siap salin.
  - **Agent 2**: Tahap 1 menyusun outline (tertahan di `outline_approval`); Tahap 2 menyusun teks berbasis data asli klien (tidak mengarang fakta, menandai `[PERLU KONFIRMASI KLIEN: ...]`) dan merakit file **`.docx` asli** dengan margin presisi `cm → twips`, native `Heading 1`/`Heading 2`, field **Daftar Isi otomatis Word**, serta **Section Break** pemisah halaman Romawi (`i, ii, iii`) dan Arab (`1, 2, 3`).
  - **Agent 3**: audit otomatis typo (termasuk kata terlarang), konsistensi istilah, kelengkapan bab vs panduan, dan sisa `[PERLU KONFIRMASI KLIEN]` → skor `0–100` + checklist Eksekutif.
- **Content Flywheel Bridge (`POST /api/v1/orders/{id}/flywheel`)**: khusus order `completed_acc`, melakukan *double-pass PII scrubbing* (menghapus nama, WA, email, NIM/NIS, sekolah/kampus, dan instansi) lalu mengirim 1 kartu ide `before_after` / `tutorial` berstatus `pending` ke **`Research & Ide`**.
- **Upload Multipart Satu Langkah**: `POST /api/v1/carousels` menerima metadata + banyak slide gambar (`PNG`/`JPG`/`WebP`) sekaligus, plus dukungan `external_id` agar *retry* dari agent bersifat **idempotent** (tidak bikin duplikat).
- **Hemat RAM (Tanpa Re-encode)**: backend memeriksa *magic bytes* dan membaca resolusi (`width`×`height`) langsung dari header file agar RAM container Hack Club Nest tetap irit; konversi PNG/WebP → JPEG dijalankan di browser (Canvas 2D).
- **Storage Pluggable**: `STORAGE_BACKEND=local` untuk development tanpa kredensial cloud, dan `STORAGE_BACKEND=r2` (pure-Rust AWS SigV4) untuk production **Cloudflare R2**.
- **Dokumentasi Interaktif**: otomatis tersedia di `GET /docs` (Scalar) dan `GET /openapi.json`.

### Frontend (`frontend/` — SvelteKit 5 + Tailwind CSS v4)
- **Desain Cobalt Fold (`diformat.id` V1.0)**: mengikuti brand kit resmi Figma — **Paper `#FAF9F6`**, **Ink `#0F172A`**, **Cobalt `#2563EB`**, **Fold Tint `#93C5FD`**, dan **Stabilo `#FEF08A`**, dengan dukungan Light & Dark Mode serta sidebar compact bergaya Cloudflare (`176px` / `46px`) berlabel grup **Divisi**.
- **Divisi Marketing (`/marketing`)**: live snapshot 7 hari, arsip laporan mingguan master-detail, kartu **Note Singkat** Stabilo (siap salin), grafik tren 7 hari & sebaran kategori (pure CSS), analisis dampak, rencana aksi, top content, feedback/ACC Eksekutif, dan modal generate laporan (rentang tanggal, fokus prompt LLM, & input metrik manual opsional).
- **Halaman Instagram Unified Login (`/integrations/instagram`)**: tombol OAuth satu klik (`prompt=login`), mode Developer System-User Token, switcher multi-akun, cek kuota 24 jam, tombol verifikasi & subscribe webhook, daftar URL callback siap salin, serta log event webhook terbaru.
- **Form Intake Publik (`/order`)**: formulir kirim order untuk klien (jenis PKL/KKN/LPJ, Paket Rapi/Lengkap, upload `.docx` mentah, buku panduan, foto kegiatan) + tab **Cek Status Order** non-PII.
- **Orders & Docs (`/orders`, `/orders/[id]`)**: strip pipeline 7 tahap, modal input order cepat admin, tombol *Copy Link `/order`*, workbench dengan Panel Agent 1–3, preview teks dengan Stabilo pada `[PERLU KONFIRMASI KLIEN]`, tombol download `.docx`, serta tombol **Kirim ke Tim Riset (Anonymized Case Study)**.
- **Notifikasi & Persetujuan (`/inbox` + Bell Popover)**: popover cepat di kanan atas navbar dan halaman penuh `/inbox` untuk semua 6 gerbang persetujuan.
- **Research & Ide (`/research`)**: kartu ide konten (`BEFORE–AFTER` / `TUTORIAL`), badge **Anonymized Case Study** dengan laporan PII scrubbing, filter status, dan tombol **Jadikan Draft Carousel →**.
- **Queue & Overview (`/`)**: **AI Agent Pipeline Strip** 5 tahap (*Human-in-the-Loop*), filter pills per status, pencarian, filter kategori, sort jadwal, serta indikator `Due Now` untuk konten yang sudah waktunya tayang.
- **Carousel Workbench (`/carousels/[id]`)**:
  - Panel **Instagram Unified Login** dengan preflight otomatis (cek akun aktif, JPEG, HTTPS, batas caption & jumlah slide), 1-klik **Konversi Slide ke JPEG (Siap IG)**, dan tombol **Publish ke Instagram**.
  - Editor metadata lengkap (caption dengan counter `2200` karakter, hashtags, kategori, tags, jadwal posting, catatan internal).
  - Upload tambahan slide, ubah `alt_text`, atur urutan naik/turun, dan hapus slide satuan.
  - **Instagram Carousel Live Preview** (toggle rasio `4:5` & `1:1`, swipe antar slide, preview caption + hashtags, 1-klik copy caption & URL slide).
  - Tombol *Approve → Ready*, *Unlock / Retry*, *Archive*, *Hard Delete*, serta **Timeline Activity Log**.
- **API Keys Manager (`/keys`)**: buat/cabut Bearer key per agent (termasuk scope `orders:*`, `research:*`, dan `marketing:*`) + **generator snippet `curl`** siap salin (termasuk tab `IG Publish` & `Marketing Weekly`).

---

## Struktur Folder

```text
dashboard/
├── backend/                  # Server Rust Axum + SQLite + Cloudflare R2
│   ├── migrations/           # 0001_init.sql .. 0004_marketing_weekly_reports.sql
│   ├── src/
│   │   ├── routes/           # auth, api_keys, carousels, instagram, marketing, orders, research, permissions, openapi
│   │   ├── marketing.rs      # Weekly telemetry collector, LLM analyzer, scheduler
│   │   ├── instagram.rs      # Meta Unified Login OAuth, SUAT AES-256-GCM, publishing & webhooks
│   │   ├── agents.rs         # Agent 1–3 & Content Flywheel PII scrubber
│   │   ├── docx_engine.rs    # Pure-Rust OOXML .docx builder & text extractor
│   │   ├── llm.rs            # OpenAI-compatible client (opsional, auto-fallback)
│   │   ├── auth.rs           # Argon2id, JWT, SHA-256 API keys & extractor
│   │   ├── config.rs         # Parsing environment variables
│   │   ├── db.rs             # SQLite WAL pool & bootstrap admin
│   │   ├── media.rs          # Validasi magic bytes & dimensi gambar
│   │   └── storage.rs        # Pluggable Local & Cloudflare R2 (SigV4)
│   └── tests/                # api_integration, orders_workflow, instagram_unified_login, marketing_weekly
├── frontend/                 # SvelteKit 5 Static SPA (Cloudflare Pages/Workers)
│   ├── src/lib/components/   # Logo, AppShell, InstagramPreview, Modal, Timeline, dll.
│   ├── src/lib/imageConvert.ts # Konversi PNG/WebP → JPEG di browser (white background)
│   ├── src/lib/stores/       # auth, theme, toast, inbox (live pending badge)
│   ├── src/routes/           # /login, /order, /, /orders, /orders/[id], /inbox, /research, /marketing, /carousels/[id], /integrations/instagram, /keys
│   ├── static/_redirects     # SPA fallback untuk Cloudflare Pages
│   └── wrangler.jsonc        # Konfigurasi Cloudflare Workers Static Assets
├── deploy/nest/              # Unit systemd, Caddyfile.example, dan deploy.sh
├── .github/workflows/        # CI test + build binary Linux x86_64 otomatis
├── .agents/environment.json  # Auto-setup repo di environment remote
└── .env.example              # Template variabel environment lengkap
```

---

## Menjalankan Secara Lokal (5 Menit, Tanpa R2)

Mode default memakai **`STORAGE_BACKEND=local`**, jadi kamu bisa langsung mencoba dashboard dan upload gambar tanpa setup Cloudflare R2 dulu.

### Prasyarat
- **Rust** (`cargo`, `rustc`) — terbaru stabil
- **Node.js 22+** dan **pnpm** (`corepack enable` atau `npm i -g pnpm`)

### 1. Siapkan Environment Variables
```bash
cp backend/.env.example backend/.env
cp frontend/.env.example frontend/.env
```
Buka `backend/.env`, lalu isi minimal:
- `JWT_SECRET` — generate acak dengan `openssl rand -hex 32`
- `ADMIN_PASSWORD` — password awal akun `admin`

### 2. Jalankan Backend
```bash
cargo run --manifest-path backend/Cargo.toml
```
Backend akan berjalan di `http://localhost:8080`.
- Health check: `http://localhost:8080/health`
- API Docs interaktif: `http://localhost:8080/docs`

### 3. Jalankan Frontend
Di terminal baru:
```bash
pnpm --dir frontend install
pnpm --dir frontend dev
```
Buka `http://localhost:5173`, lalu login memakai `ADMIN_USERNAME` (default `admin`) dan `ADMIN_PASSWORD` yang kamu set di `backend/.env`.

---

## Daftar Variabel Environment

| Variabel | Default | Keterangan |
| --- | --- | --- |
| `HOST` | `0.0.0.0` | Alamat bind backend. |
| `PORT` | `8080` | Port server backend. |
| `DATABASE_URL` | `sqlite://./data/dashboard.db` | Path file SQLite (folder otomatis dibuat). |
| `JWT_SECRET` | *(wajib)* | Secret acak min. 32 karakter untuk signing JWT admin. |
| `JWT_TTL_HOURS` | `168` | Masa berlaku JWT login admin (default 7 hari). |
| `ADMIN_USERNAME` | `admin` | Username admin awal saat database masih kosong. |
| `ADMIN_PASSWORD` | *(wajib awal)* | Password admin awal (hanya dipakai saat bootstrap pertama kali). |
| `CORS_ALLOWED_ORIGINS` | `https://dashboard.diformat.id,https://diformat.id,https://www.diformat.id,...` | Origin frontend yang diizinkan (pisahkan koma, tanpa trailing slash). |
| `STORAGE_BACKEND` | `local` | Pilih `local` (dev) atau `r2` (production Cloudflare R2). |
| `LOCAL_STORAGE_DIR` | `./data/uploads` | Folder penyimpanan file lokal (dipakai saat `STORAGE_BACKEND=local`). |
| `PUBLIC_MEDIA_BASE_URL` | `http://localhost:8080/media` | URL publik prefix file slide (di R2 isi mis. `https://cdn.diformat.id`). |
| `R2_ACCOUNT_ID` | *(wajib jika `r2`)* | Cloudflare Account ID. |
| `R2_ENDPOINT` | *(opsional)* | Override endpoint S3 (default `https://<R2_ACCOUNT_ID>.r2.cloudflarestorage.com`). |
| `R2_BUCKET` | *(wajib jika `r2`)* | Nama bucket R2. |
| `R2_ACCESS_KEY_ID` | *(wajib jika `r2`)* | Access Key ID dari token R2 API. |
| `R2_SECRET_ACCESS_KEY` | *(wajib jika `r2`)* | Secret Access Key dari token R2 API. |
| `R2_REGION` | `auto` | Region signing SigV4 untuk R2. |
| `MAX_SLIDE_BYTES` | `10485760` | Batas ukuran per slide (default 10 MB). |
| `MAX_SLIDES_PER_CAROUSEL` | `20` | Batas jumlah slide per carousel (sesuai limit IG). |
| `MAX_BODY_BYTES` | `104857600` | Batas ukuran total 1 request multipart (default 100 MB). |
| `CLAIM_LEASE_SECONDS` | `900` | Durasi lock publishing agent dalam detik (default 15 menit). |
| `LLM_BASE_URL` | *(opsional)* | Base URL API OpenAI-compatible (mis. `https://api.openai.com/v1` atau endpoint Groq/OpenRouter). |
| `LLM_API_KEY` | *(opsional)* | API key LLM. Jika kosong, Agent 1–3 & Flywheel otomatis memakai fallback deterministik. |
| `LLM_MODEL` | `gpt-4o-mini` | Nama model LLM yang digunakan Agent 1–3, PII scrubber, & Divisi Marketing. |
| `MARKETING_AUTO_WEEKLY_ENABLED` | `true` | Aktifkan scheduler otomatis laporan mingguan **Divisi Marketing**. |
| `MARKETING_WEEKLY_DAY` | `monday` | Hari eksekusi otomatis mingguan (`monday`..`sunday`). |
| `MARKETING_WEEKLY_HOUR_UTC` | `1` | Jam UTC eksekusi otomatis (`1` = `08:00 WIB`). |
| `PUBLIC_INTAKE_RATE_LIMIT_PER_HOUR` | `20` | Batas pengiriman form publik `/api/v1/public/orders` per IP per jam. |
| `ADMIN_LOGIN_RATE_LIMIT_MAX` | `10` | Batas percobaan login admin (`POST /api/v1/auth/login`) per IP dalam window. |
| `ADMIN_LOGIN_RATE_LIMIT_WINDOW_SECS` | `900` | Durasi window rate limit login admin (detik; default 15 menit). |
| `PUBLIC_ORDER_READ_RATE_LIMIT_MAX` | `30` | Batas cek status order (`GET`/`POST /api/v1/public/orders/{order_code}`) per IP dalam window. |
| `PUBLIC_ORDER_READ_RATE_LIMIT_WINDOW_SECS` | `900` | Durasi window rate limit cek status order (detik; default 15 menit). |
| `META_APP_ID` | *(opsional)* | Meta App ID untuk Instagram API with Unified Login. |
| `META_APP_SECRET` | *(opsional)* | Meta App Secret (dipakai server-side untuk code exchange, HMAC webhook, & `signed_request`). |
| `META_UNIFIED_LOGIN_CONFIG_ID` | *(opsional)* | Facebook Login for Business Configuration ID (`config_id`). |
| `META_OAUTH_REDIRECT_URI` | *(opsional)* | URL HTTPS callback OAuth di backend (`.../api/v1/integrations/instagram/oauth/callback`). |
| `META_GRAPH_VERSION` | `v27.0` | Versi Meta Graph API. |
| `META_GRAPH_BASE_URL` | `https://graph.facebook.com` | Host Graph API (Unified Login menggunakan `graph.facebook.com`). |
| `META_OAUTH_DIALOG_BASE_URL` | `https://www.facebook.com/dialog/oauth` | Endpoint OAuth Dialog Facebook Login for Business. |
| `META_WEBHOOK_VERIFY_TOKEN` | *(opsional)* | Verify token untuk handshake `GET /api/v1/webhooks/meta`. |
| `FRONTEND_BASE_URL` | origin pertama CORS | URL dashboard frontend untuk redirect balik seusai OAuth callback. |
| `META_TOKEN_ENCRYPTION_KEY` | derivasi `JWT_SECRET` | Kunci enkripsi AES-256-GCM token SUAT di SQLite (`openssl rand -hex 32`). |
| `META_CONFIGURED_PERMISSIONS` | `instagram_basic,instagram_content_publish` | Daftar izin fallback bila `/me/permissions` tidak mengembalikan data. |
| `META_ALLOW_INSECURE_MEDIA_URLS` | `false` | Izinkan URL non-HTTPS hanya untuk testing lokal/mock server. |
| `META_CONTAINER_POLL_INTERVAL_MS` | `2000` | Jeda polling status container media Meta (ms). |
| `META_CONTAINER_POLL_MAX_ATTEMPTS` | `20` | Maksimal percobaan polling container hingga `FINISHED`. |
| `PUBLIC_API_BASE_URL` | `https://api.diformat.id` | Variabel **frontend**: URL publik backend Axum. |

### Cara Setup Cloudflare R2 (Production)
1. Buka **Cloudflare Dashboard → R2 Object Storage** → buat bucket baru (mis. `diformat-media`).
2. Di tab **Settings** bucket tersebut, aktifkan **Public Access** — paling rapi pakai **Custom Domain** (mis. `cdn.diformat.id`), atau bisa pakai subdomain `r2.dev` untuk tahap awal.
3. Kembali ke halaman **R2 → Manage R2 API Tokens → Create API token**:
   - Permission: **Object Read & Write**
   - Scope: batasi ke bucket `diformat-media` saja.
4. Catat **Account ID**, **Access Key ID**, dan **Secret Access Key**, lalu masukkan ke `.env` di server Nest dengan `STORAGE_BACKEND=r2` dan `PUBLIC_MEDIA_BASE_URL=https://cdn.diformat.id`.

> Karena database hanya menyimpan `storage_key` relatif, kalau suatu saat kamu ganti domain CDN R2, cukup ubah `PUBLIC_MEDIA_BASE_URL` dan restart server — seluruh URL slide lama otomatis ikut berubah.

---

## Integrasi Instagram API with Unified Login (Meta 2026)

Sejak **Oktober–Desember 2026**, Meta menutup **Instagram API with Instagram Login** untuk aplikasi baru dan merilis fitur baru eksklusif di **Instagram API with Unified Login**. Dashboard `diformat.id` sudah kompatibel penuh dengan standar baru ini:

- **Login via `config_id` (tanpa parameter `scope`):** user bisa login pakai Instagram maupun Facebook tanpa perlu Facebook Page.
- **Single-hop token exchange:** `GET https://graph.facebook.com/v27.0/oauth/access_token` menghasilkan **Business Integration System User Access Token (SUAT)** yang dienkripsi **AES-256-GCM** di SQLite.
- **Discovery multi-akun:** `GET /me?fields=id,client_business_id` → `GET /me/assigned_instagram_accounts?fields=id,username` (paginasi otomatis).
- **Wajib JPEG & HTTPS publik:** Instagram Content Publishing API hanya menerima **JPEG (≤ 8 MB)** dari URL HTTPS publik (Cloudflare R2). Modal upload baru & workbench carousel menyediakan **auto-konversi PNG/WebP → JPEG langsung di browser** (latar putih) agar RAM backend Nest tetap irit.
- **Endpoint otomatis & manual:**
  - Cek kesiapan: `GET /api/v1/carousels/{id}/instagram-preflight`
  - Publish langsung via server: `POST /api/v1/carousels/{id}/publish-now`
  - OAuth & Manajemen: `/api/v1/integrations/instagram/*` (halaman **`Integrasi → Instagram`**)
  - Webhook & App Review callbacks: `/api/v1/webhooks/meta`, `/deauthorize`, `/data-deletion`

### Langkah Setup Meta App Dashboard
1. Buat Meta App yang dimiliki **Business Portfolio** dengan use case **Manage messaging & content on Instagram**.
2. Buka **Customize → API setup with Unified login**, lalu buat konfigurasi Facebook Login for Business berlabel **Instagram Login Compatible**.
3. Pilih tipe token **System-user access token** dan aktifkan izin minimal `instagram_basic` serta `instagram_content_publish`.
4. Salin **OAuth Redirect URI**, **Webhook Callback URL**, **Webhook Verify Token** (otomatis dibuat & bisa di-regenerate), **Deauthorize**, dan **Data Deletion Callback URL** langsung dari halaman **`/integrations/instagram`** di dashboard.
5. Simpan `META_APP_ID`, `META_APP_SECRET` *(dienkripsi AES-256-GCM di SQLite)*, `META_UNIFIED_LOGIN_CONFIG_ID`, `META_OAUTH_REDIRECT_URI`, serta `FRONTEND_BASE_URL` langsung melalui form pengaturan di **`/integrations/instagram`** (aktif tanpa restart, override `.env`) — atau isi manual di `backend/.env`.
6. Selama masih Development Mode, undang akun IG profesional sebagai **Instagram Tester** (atau gunakan fitur **Mode Developer: Hubungkan via System-User Token** di halaman Instagram dashboard).

---

## Panduan Integrasi Agent API

Semua endpoint di bawah `/api/v1/*` (kecuali `/auth/login`, `/api/v1/public/*`, `/api/v1/webhooks/meta*`, dan OAuth callback) wajib mengirim header:

```http
Authorization: Bearer dfmt_live_xxxxxxxxxxxxxxxxxxxx
```

Buat token terpisah di halaman **API Keys** pada dashboard. Dokumentasi lengkap dan *interactive try-it* ada di **`/docs`**.

### 1. Agent Generator: Upload Carousel Sekaligus (Multipart)
Tambahkan `external_id` agar jika script mengalami *retry*, backend mengembalikan `200 OK` dengan header `X-Idempotent-Replay: true` tanpa mengupload duplikat.

```bash
curl -X POST "https://api.diformat.id/api/v1/carousels" \
  -H "Authorization: Bearer dfmt_live_GENERATOR_KEY" \
  -F "external_id=batch-2026-12-24-01" \
  -F "title=5 Tips Format Skripsi Rapi" \
  -F "caption=Simpan biar BAB 1 kamu langsung ACC dosen." \
  -F 'hashtags=["#skripsi","#diformat","#mahasiswa"]' \
  -F "category=edukasi" \
  -F "tags=word,tutorial" \
  -F "aspect_ratio=4:5" \
  -F "status=draft" \
  -F "slides=@./slide-1.png" \
  -F "slides=@./slide-2.png" \
  -F "slides=@./slide-3.png"
```

### 2. Cek Antrean Carousel yang Siap Diposting
```bash
curl -sS "https://api.diformat.id/api/v1/carousels?status=ready&due_before=now&sort=scheduled_asc" \
  -H "Authorization: Bearer dfmt_live_PUBLISHER_KEY" | jq
```

### 3. Ambil & Kunci 1 Carousel Secara Atomik (`claim-next`)
Kalau tidak ada antrean yang siap tayang, server mengembalikan `204 No Content`.

```bash
curl -i -X POST "https://api.diformat.id/api/v1/carousels/claim-next" \
  -H "Authorization: Bearer dfmt_live_PUBLISHER_KEY" \
  -H "Content-Type: application/json" \
  -d '{"only_due": true, "lease_seconds": 900}'
```

### 4. Lapor Hasil Publish ke Instagram
- **Jika sukses:**
```bash
curl -X POST "https://api.diformat.id/api/v1/carousels/<CAROUSEL_ID>/published" \
  -H "Authorization: Bearer dfmt_live_PUBLISHER_KEY" \
  -H "Content-Type: application/json" \
  -d '{"ig_post_id": "17999999999", "ig_permalink": "https://www.instagram.com/p/XXXX/"}'
```
- **Jika gagal:**
```bash
curl -X POST "https://api.diformat.id/api/v1/carousels/<CAROUSEL_ID>/failed" \
  -H "Authorization: Bearer dfmt_live_PUBLISHER_KEY" \
  -H "Content-Type: application/json" \
  -d '{"error": "Instagram Graph API rate limit"}'
```

---

## Deploy Backend ke Hack Club Nest

> **Penting:** Jangan menjalankan `cargo build --release` langsung di server Hack Club Nest (RAM 2 GB) karena berisiko kehabisan memori (OOM). Gunakan binary Linux `x86_64` hasil build otomatis GitHub Actions di `.github/workflows/ci-release.yml`.

1. **Buat Release di GitHub** dengan push tag versi:
   ```bash
   git tag v0.1.0
   git push origin v0.1.0
   ```
   Tunggu workflow **CI & Release Binary** selesai dan menghasilkan aset `diformat-dashboard-linux-x86_64.tar.gz`.

2. **SSH ke Hack Club Nest**, siapkan folder & file `.env`:
   ```bash
   mkdir -p ~/diformat-dashboard/data
   curl -fsSL https://raw.githubusercontent.com/diformat/dashboard/main/backend/.env.example -o ~/diformat-dashboard/.env
   nano ~/diformat-dashboard/.env
   ```
   Pastikan nilai penting ini sudah sesuai:
   - `JWT_SECRET` (gunakan `openssl rand -hex 32`)
   - `ADMIN_PASSWORD` (password kuat)
   - `STORAGE_BACKEND=r2` beserta seluruh `R2_*` dan `PUBLIC_MEDIA_BASE_URL`
   - `CORS_ALLOWED_ORIGINS=https://dashboard.diformat.id,https://diformat.id,https://www.diformat.id` (domain Cloudflare frontend kamu)

3. **Unduh binary dengan `deploy.sh`**:
   ```bash
   curl -fsSL https://raw.githubusercontent.com/diformat/dashboard/main/deploy/nest/deploy.sh -o ~/diformat-dashboard/deploy.sh
   chmod +x ~/diformat-dashboard/deploy.sh
   REPO="diformat/dashboard" APP_DIR="$HOME/diformat-dashboard" ~/diformat-dashboard/deploy.sh
   ```
   *(Jika repository bersifat private, install & login `gh` CLI dulu di Nest agar `deploy.sh` bisa mengunduh release asset otomatis.)*

4. **Jalankan sebagai `systemd` service** menggunakan template [deploy/nest/diformat-dashboard.service](deploy/nest/diformat-dashboard.service) (sesuaikan `YOUR_NEST_USER`), lalu enable & start:
   ```bash
   mkdir -p ~/.config/systemd/user
   # Salin & edit YOUR_NEST_USER serta ExecStart/EnvironmentFile
   systemctl --user daemon-reload
   systemctl --user enable --now diformat-dashboard
   ```

5. **Konfigurasi Reverse Proxy Caddy** menggunakan contoh di [deploy/nest/Caddyfile.example](deploy/nest/Caddyfile.example). Pastikan baris `request_body { max_size 110MB }` ikut terpasang agar upload carousel multi-slide tidak ditolak oleh proxy.

---

## Deploy Frontend ke Cloudflare

Frontend dibangun sebagai **Static SPA** sehingga bisa di-host gratis di **Cloudflare Pages** maupun **Cloudflare Workers Static Assets**.

### Opsi A — Cloudflare Pages (Dashboard Git)
1. Hubungkan repo GitHub `diformat/dashboard` ke **Cloudflare Pages**.
2. Pengaturan build:
   - **Root directory:** `frontend`
   - **Build command:** `pnpm build`
   - **Build output directory:** `build`
3. Tambahkan **Environment Variable**:
   - `PUBLIC_API_BASE_URL` = `https://api.diformat.id` *(URL backend Nest kamu, tanpa trailing slash)*
4. Deploy! File `frontend/static/_redirects` otomatis menangani refresh halaman dinamis seperti `/carousels/<id>`.

### Opsi B — Cloudflare Workers Static Assets (`wrangler`)
File [frontend/wrangler.jsonc](frontend/wrangler.jsonc) sudah siap pakai:
```bash
cd frontend
PUBLIC_API_BASE_URL=https://api.diformat.id pnpm build
npx wrangler deploy
```

> Setelah frontend online, jangan lupa masukkan URL domain Cloudflare kamu ke `CORS_ALLOWED_ORIGINS` di `.env` backend Nest lalu restart service-nya.

---

## Perintah Development & Testing

```bash
# Test backend (unit + integration)
cargo test --manifest-path backend/Cargo.toml

# Format & lint backend
cargo fmt --manifest-path backend/Cargo.toml --check
cargo clippy --manifest-path backend/Cargo.toml --all-targets

# Type-check & build frontend
pnpm --dir frontend check
pnpm --dir frontend build
```
