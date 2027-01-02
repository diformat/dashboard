export type CarouselStatus =
	| 'draft'
	| 'in_review'
	| 'ready'
	| 'publishing'
	| 'published'
	| 'failed'
	| 'archived';

export type AspectRatio = '4:5' | '1:1';

export type ApiScope =
	| 'carousels:read'
	| 'carousels:write'
	| 'carousels:publish'
	| 'orders:read'
	| 'orders:write'
	| 'research:read'
	| 'research:write'
	| 'marketing:read'
	| 'marketing:write'
	| 'scout:read'
	| 'scout:write';

export interface Slide {
	id: string;
	carousel_id: string;
	position: number;
	storage_key: string;
	url: string;
	filename: string;
	mime_type: string;
	size_bytes: number;
	width: number;
	height: number;
	alt_text: string;
	created_at: string;
}

export interface Activity {
	id: string;
	carousel_id: string;
	actor_type: string;
	actor_id: string;
	actor_label: string;
	action: string;
	details: Record<string, unknown>;
	created_at: string;
}

export interface Carousel {
	id: string;
	external_id: string | null;
	title: string;
	caption: string;
	hashtags: string[];
	category: string | null;
	tags: string[];
	notes: string;
	aspect_ratio: AspectRatio;
	status: CarouselStatus;
	scheduled_at: string | null;
	locked_by: string | null;
	locked_until: string | null;
	ig_post_id: string | null;
	ig_permalink: string | null;
	last_error: string | null;
	created_by: string;
	created_at: string;
	updated_at: string;
	published_at: string | null;
	slides: Slide[];
}

export interface CarouselDetail extends Carousel {
	activities: Activity[];
}

export interface CarouselListResponse {
	items: Carousel[];
	total: number;
	limit: number;
	offset: number;
}

export interface StatusCounts {
	draft: number;
	in_review: number;
	ready: number;
	publishing: number;
	published: number;
	failed: number;
	archived: number;
}

export interface StatsResponse {
	total_carousels: number;
	total_slides: number;
	total_storage_bytes: number;
	ready_due_count: number;
	stuck_publishing_count: number;
	by_status: StatusCounts;
}

export interface LoginResponse {
	token: string;
	token_type: string;
	expires_at: string;
	username: string;
}

export interface MeResponse {
	principal_type: string;
	id: string;
	label: string;
	scopes: string[];
}

export interface ApiKey {
	id: string;
	name: string;
	key_prefix: string;
	scopes: string[];
	created_at: string;
	last_used_at: string | null;
	expires_at: string | null;
	revoked_at: string | null;
}

export interface CreateApiKeyResponse {
	api_key: ApiKey;
	raw_key: string;
}

export interface UpdateCarouselPayload {
	external_id?: string | null;
	title?: string;
	caption?: string;
	hashtags?: string[];
	category?: string | null;
	tags?: string[];
	notes?: string;
	aspect_ratio?: AspectRatio;
	status?: CarouselStatus;
	scheduled_at?: string | null;
	ig_post_id?: string | null;
	ig_permalink?: string | null;
}

// ============================================================
// Orders & Document Production, Research & Ide, Inbox Permission
// ============================================================

export type ReportType = 'pkl' | 'kkn' | 'lpj' | 'lainnya';
export type PackageType = 'paket_rapi' | 'paket_lengkap';
export type OrderStatus =
	| 'intake_pending'
	| 'quoted'
	| 'outline_approval'
	| 'drafting'
	| 'qa_review'
	| 'ready_to_send'
	| 'completed_acc';

export interface MarginCm {
	top: number;
	left: number;
	bottom: number;
	right: number;
}

export interface ExtractedGuideline {
	margin_cm: MarginCm;
	paper_size: string;
	font_family: string;
	font_size: number;
	line_spacing: number;
	roman_sections: string[];
	arabic_start_chapter: string;
	required_chapters: string[];
	missing_materials: string[];
}

export interface QuoteBreakdownItem {
	label: string;
	amount_idr: number;
}

export interface QuoteEstimate {
	base_price_idr: number;
	estimated_pages: number;
	urgency_level: string;
	urgency_multiplier: number;
	urgency_fee_idr: number;
	complexity_fee_idr: number;
	total_price_idr: number;
	breakdown: QuoteBreakdownItem[];
	rationale: string;
}

export interface OutlineSubsection {
	title: string;
	bullet_points: string[];
	needs_confirmation_items: string[];
}

export interface OutlineChapter {
	number: number;
	title: string;
	numbering_type: string;
	subsections: OutlineSubsection[];
}

export interface DraftSubsection {
	title: string;
	paragraphs: string[];
}

export interface DraftChapter {
	number: number;
	title: string;
	numbering_type: string;
	subsections: DraftSubsection[];
}

export interface QaIssue {
	location: string;
	issue: string;
	suggestion: string;
}

export interface QaChapterCheck {
	required_chapter: string;
	present: boolean;
	note: string;
}

export interface QaChecklistItem {
	label: string;
	passed: boolean;
	detail: string;
}

export interface QaReport {
	score: number;
	passed: boolean;
	typos: QaIssue[];
	term_consistency: QaIssue[];
	chapter_completeness: QaChapterCheck[];
	confirmation_markers: QaIssue[];
	checklist: QaChecklistItem[];
	summary: string;
}

export interface OrderFile {
	id: string;
	order_id: string;
	file_kind: string;
	storage_key: string;
	url: string;
	filename: string;
	mime_type: string;
	size_bytes: number;
	created_at: string;
}

export interface OrderActivity {
	id: string;
	order_id: string;
	actor_type: string;
	actor_id: string;
	actor_label: string;
	action: string;
	details: Record<string, unknown>;
	created_at: string;
}

export interface Order {
	id: string;
	order_code: string;
	client_name: string;
	client_wa: string;
	major: string;
	institution_name: string;
	report_type: ReportType;
	package_type: PackageType;
	deadline_at: string;
	status: OrderStatus;
	raw_notes: string;
	guideline_text: string;
	raw_docx_extracted_text: string;
	extracted_guideline: ExtractedGuideline | null;
	quote_estimate: QuoteEstimate | null;
	wa_reply_draft: string | null;
	outline: OutlineChapter[] | null;
	draft_sections: DraftChapter[] | null;
	generated_docx_filename: string | null;
	generated_docx_size_bytes: number | null;
	qa_report: QaReport | null;
	flywheel_idea_id: string | null;
	created_by: string;
	created_at: string;
	updated_at: string;
	completed_at: string | null;
	files: OrderFile[];
}

export interface OrderRevisionFileMeta {
	id: string;
	file_kind: string;
	filename: string;
	mime_type: string;
	size_bytes: number;
	created_at: string;
}

export interface OrderRevisionPreviewFile {
	filename: string;
	storage_key: string;
	mime_type: string;
	size_bytes: number;
	url: string;
}

export interface OrderRevision {
	id: string;
	order_id: string;
	revision_number: number;
	trigger_event: string;
	status_at_snapshot: OrderStatus;
	note: string | null;
	raw_notes_snapshot: string;
	guideline_text_snapshot: string;
	raw_docx_extracted_text_snapshot: string;
	client_files: OrderRevisionFileMeta[];
	draft_sections: DraftChapter[] | null;
	generated_docx_filename: string | null;
	generated_docx_size_bytes: number | null;
	qa_report: QaReport | null;
	qa_preview_files: OrderRevisionPreviewFile[];
	created_by: string;
	created_at: string;
}

export interface FollowupMissingItem {
	id: string;
	label: string;
	source_kind: string;
	source_label: string;
	origin_revision: number | null;
	resolved: boolean;
	resolved_reason: string | null;
}

export interface FollowupMissingSummary {
	source_mode: 'revision_log' | 'current' | 'mixed' | 'none' | string;
	source_revision_number: number | null;
	pending_count: number;
	resolved_count: number;
	items: FollowupMissingItem[];
	wa_followup_text: string | null;
}

export type ScoutRequestStatus = 'pending' | 'in_progress' | 'completed' | 'failed';

export interface ScoutSource {
	title: string;
	url: string;
	snippet?: string | null;
}

export interface CompanyProfile {
	official_name: string;
	industry?: string | null;
	address?: string | null;
	city?: string | null;
	website?: string | null;
	phone?: string | null;
	email?: string | null;
	founded_year?: string | null;
	overview?: string | null;
	vision?: string | null;
	mission: string[];
	products_services: string[];
	org_structure?: string | null;
	operating_hours?: string | null;
	additional_facts: string[];
}

export interface CompanyScrapeRequest {
	id: string;
	order_id: string | null;
	order_code: string | null;
	company_name: string;
	company_url: string | null;
	location_hint: string | null;
	focus_fields: string[];
	request_notes: string;
	status: ScoutRequestStatus;
	priority: string;
	requested_by_type: string;
	requested_by_id: string;
	requested_by_label: string;
	locked_by: string | null;
	locked_until: string | null;
	result_profile: CompanyProfile | null;
	result_summary: string | null;
	sources: ScoutSource[];
	raw_excerpt: string | null;
	scrape_method: string | null;
	llm_used: boolean;
	last_error: string | null;
	applied_to_order_at: string | null;
	applied_by: string | null;
	created_at: string;
	updated_at: string;
	completed_at: string | null;
}

export interface ScoutStatsResponse {
	total: number;
	pending: number;
	in_progress: number;
	completed: number;
	failed: number;
	applied_count: number;
}

export interface ScoutRequestListResponse {
	items: CompanyScrapeRequest[];
	total: number;
	limit: number;
	offset: number;
}

export interface CreateScoutRequestPayload {
	order_id?: string | null;
	company_name: string;
	company_url?: string | null;
	location_hint?: string | null;
	focus_fields?: string[];
	request_notes?: string;
	priority?: 'normal' | 'urgent' | string;
	run_immediately?: boolean;
}

export interface OrderScoutRequestPayload {
	company_name?: string | null;
	company_url?: string | null;
	location_hint?: string | null;
	focus_fields?: string[];
	request_notes?: string;
	priority?: 'normal' | 'urgent' | string;
	run_immediately?: boolean;
}

export interface SubmitScoutResultPayload {
	result_profile: CompanyProfile;
	result_summary?: string | null;
	sources?: ScoutSource[];
	raw_excerpt?: string | null;
	scrape_method?: string | null;
	llm_used?: boolean;
	apply_to_order?: boolean;
}

export interface OrderDetail extends Order {
	activities: OrderActivity[];
	pending_permissions: PermissionRequest[];
	revisions: OrderRevision[];
	followup_missing: FollowupMissingSummary;
	scout_requests: CompanyScrapeRequest[];
}

export interface ApplyScoutToOrderResponse {
	request: CompanyScrapeRequest;
	order: OrderDetail;
}

export interface OrderListResponse {
	items: Order[];
	total: number;
	limit: number;
	offset: number;
}

export interface OrderStatusCounts {
	intake_pending: number;
	quoted: number;
	outline_approval: number;
	drafting: number;
	qa_review: number;
	ready_to_send: number;
	completed_acc: number;
}

export interface OrderStatsResponse {
	total_orders: number;
	due_soon_count: number;
	completed_revenue_idr: number;
	by_status: OrderStatusCounts;
}

export interface UpdateOrderPayload {
	client_name?: string;
	client_wa?: string;
	major?: string;
	institution_name?: string;
	report_type?: ReportType;
	package_type?: PackageType;
	deadline_at?: string;
	status?: OrderStatus;
	raw_notes?: string;
	guideline_text?: string;
	extracted_guideline?: ExtractedGuideline;
	quote_estimate?: QuoteEstimate;
	sync_wa_reply_draft?: boolean;
	wa_reply_draft?: string;
	outline?: OutlineChapter[];
}

export interface OrderPricingConfig {
	paket_rapi_base_idr: number;
	paket_lengkap_base_idr: number;
	base_pages_included: number;
	extra_page_step: number;
	extra_page_fee_idr: number;
	base_chapters_included: number;
	extra_chapter_fee_idr: number;
	express_max_hours: number;
	express_multiplier: number;
	priority_max_hours: number;
	priority_multiplier: number;
	rounding_unit_idr: number;
}

export interface OrderPricingConfigResponse extends OrderPricingConfig {
	is_custom: boolean;
	updated_by: string | null;
	updated_at: string | null;
}

export interface UpdateOrderPricingConfigPayload {
	paket_rapi_base_idr?: number;
	paket_lengkap_base_idr?: number;
	base_pages_included?: number;
	extra_page_step?: number;
	extra_page_fee_idr?: number;
	base_chapters_included?: number;
	extra_chapter_fee_idr?: number;
	express_max_hours?: number;
	express_multiplier?: number;
	priority_max_hours?: number;
	priority_multiplier?: number;
	rounding_unit_idr?: number;
	reset_to_default?: boolean;
}

export interface PublicPricingResponse {
	paket_rapi_base_idr: number;
	paket_lengkap_base_idr: number;
	base_pages_included: number;
	extra_page_step: number;
	extra_page_fee_idr: number;
	base_chapters_included: number;
	extra_chapter_fee_idr: number;
	express_max_hours: number;
	express_multiplier: number;
	priority_max_hours: number;
	priority_multiplier: number;
}

export interface TransitionOrderStatePayload {
	target_status: OrderStatus;
	reason?: string;
	archive_snapshot?: boolean;
}

export interface PublicOrderCreateResponse {
	order_code: string;
	status: OrderStatus;
	report_type: ReportType;
	package_type: PackageType;
	deadline_at: string;
	estimated_total_idr: number | null;
	urgency_level: string | null;
	message: string;
}

export interface PublicOrderStatusResponse {
	order_code: string;
	client_name_masked: string;
	status: OrderStatus;
	status_label: string;
	status_description: string;
	progress_percent: number;
	report_type: ReportType;
	package_type: PackageType;
	deadline_at: string;
	estimated_total_idr: number | null;
	urgency_level: string | null;
	estimated_pages: number | null;
	outline_chapters: string[];
	qa_score: number | null;
	needs_client_confirmation_count: number;
	has_docx: boolean;
	generated_docx_filename: string | null;
	created_at: string;
	updated_at: string;
	completed_at: string | null;
}

// ---------- Research & Ide ----------

export type IdeaType = 'before_after' | 'tutorial';
export type IdeaStatus = 'pending' | 'approved' | 'rejected' | 'promoted';

export interface AnonymizationReport {
	scrubbed_categories: string[];
	replacements_count: number;
	pii_verified_clean: boolean;
	notes: string;
}

export interface ResearchIdea {
	id: string;
	source_type: string;
	source_order_id: string | null;
	idea_type: IdeaType;
	title: string;
	hook: string;
	angle: string;
	outline_points: string[];
	target_category: string | null;
	tags: string[];
	status: IdeaStatus;
	promoted_carousel_id: string | null;
	anonymization_report: AnonymizationReport | null;
	created_by: string;
	created_at: string;
	updated_at: string;
}

export interface ResearchListResponse {
	items: ResearchIdea[];
	total: number;
}

export interface CreateResearchIdeaPayload {
	idea_type: IdeaType;
	title: string;
	hook?: string;
	angle?: string;
	outline_points?: string[];
	target_category?: string | null;
	tags?: string[];
	source_type?: string;
}

export interface UpdateResearchIdeaPayload {
	idea_type?: IdeaType;
	title?: string;
	hook?: string;
	angle?: string;
	outline_points?: string[];
	target_category?: string | null;
	tags?: string[];
	status?: IdeaStatus;
}

// ---------- Inbox Permission ----------

export type PermissionGateType =
	| 'order_quote'
	| 'order_outline'
	| 'order_qa'
	| 'research_idea'
	| 'carousel_publish'
	| 'marketing_weekly_report';

export type PermissionStatus = 'pending' | 'approved' | 'rejected';

export interface PermissionRequest {
	id: string;
	gate_type: PermissionGateType;
	entity_type: string;
	entity_id: string;
	title: string;
	summary: string;
	payload: Record<string, unknown>;
	status: PermissionStatus;
	decision_note: string | null;
	decided_by: string | null;
	decided_at: string | null;
	created_by: string;
	created_at: string;
}

export interface PermissionListResponse {
	items: PermissionRequest[];
	pending_count: number;
	total: number;
}

// ---------- Instagram API with Unified Login (Meta 2026) ----------

export interface InstagramConfigSummary {
	configured: boolean;
	missing_env_vars: string[];
	graph_version: string;
	graph_host: string;
	login_type: string;
	has_app_id: boolean;
	has_app_secret: boolean;
	has_config_id: boolean;
	has_webhook_verify_token: boolean;
	app_id: string | null;
	unified_login_config_id: string | null;
	webhook_verify_token: string | null;
	has_db_overrides: boolean;
	oauth_redirect_uri: string | null;
	configured_permissions: string[];
	allow_insecure_media_urls: boolean;
	frontend_base_url: string | null;
}

export interface UpdateInstagramConfigPayload {
	app_id?: string | null;
	app_secret?: string | null;
	clear_app_secret?: boolean;
	unified_login_config_id?: string | null;
	oauth_redirect_uri?: string | null;
	webhook_verify_token?: string | null;
	regenerate_webhook_verify_token?: boolean;
	frontend_base_url?: string | null;
}

export interface InstagramQuota {
	quota_usage: number;
	quota_total: number | null;
	quota_duration_seconds: number | null;
	remaining: number | null;
	checked_at: string;
}

export interface InstagramConnection {
	id: string;
	ig_account_id: string;
	username: string | null;
	name: string | null;
	profile_picture_url: string | null;
	followers_count: number | null;
	media_count: number | null;
	login_mode: string;
	token_type: string;
	token_expires_at: string | null;
	client_business_id: string | null;
	system_user_id: string | null;
	config_id: string | null;
	granted_scopes: string[];
	permissions_source: string;
	status: string;
	is_active: boolean;
	webhook_subscribed: boolean;
	webhook_fields: string[];
	webhook_checked_at: string | null;
	last_error: string | null;
	last_verified_at: string | null;
	connected_by: string;
	connected_at: string;
	updated_at: string;
}

export interface InstagramWebhookEvent {
	id: string;
	object_type: string;
	ig_account_id: string | null;
	field: string | null;
	summary: string;
	received_at: string;
}

export interface InstagramStatusResponse {
	config: InstagramConfigSummary;
	connections: InstagramConnection[];
	active_connection_id: string | null;
	quota: InstagramQuota | null;
	quota_error: string | null;
	recent_webhook_events: InstagramWebhookEvent[];
}

export interface StartInstagramOAuthResponse {
	authorization_url: string;
	state: string;
	expires_at: string;
}

export interface ManualConnectInstagramResponse {
	discovered_count: number;
	connections: InstagramConnection[];
	active_connection_id: string | null;
}

export interface InstagramPreflightSlideIssue {
	slide_id: string;
	position: number;
	filename: string;
	mime_type: string;
	url: string;
	issues: string[];
}

export interface InstagramPreflightResponse {
	ready_to_publish: boolean;
	has_active_connection: boolean;
	active_account_id: string | null;
	active_username: string | null;
	connection_status: string | null;
	caption_length: number;
	max_caption_length: number;
	slide_count: number;
	max_slides: number;
	is_single_image: boolean;
	non_jpeg_slide_ids: string[];
	blocking_issues: string[];
	warnings: string[];
	slide_issues: InstagramPreflightSlideIssue[];
}

// ---------- Divisi Marketing — Weekly Reports & LLM Analytics ----------

export type MarketingReportStatus = 'submitted' | 'acknowledged' | 'revision_requested';

export interface MarketingCategoryMetric {
	category: string;
	count: number;
}

export interface MarketingDailyPoint {
	date: string;
	label: string;
	posts_published: number;
	orders_received: number;
	interactions: number;
}

export interface MarketingMetricsSnapshot {
	posts_published: number;
	posts_created: number;
	carousels_ready: number;
	carousels_in_review: number;
	carousels_failed: number;
	research_ideas_created: number;
	orders_incoming: number;
	orders_completed: number;
	orders_revenue_idr: number;
	followers_total: number | null;
	followers_delta: number | null;
	reach: number | null;
	impressions: number | null;
	profile_visits: number | null;
	likes: number;
	comments: number;
	saves: number;
	shares: number;
	dm_inquiries: number;
	engagement_rate_pct: number;
	top_post_title: string | null;
	top_post_permalink: string | null;
	category_breakdown: MarketingCategoryMetric[];
	daily_trend: MarketingDailyPoint[];
}

export interface MarketingAnalysisPoint {
	area: string;
	finding: string;
	impact: 'positive' | 'neutral' | 'warning' | string;
	metric_highlight: string | null;
}

export interface MarketingContentHighlight {
	title: string;
	format: string;
	metric_label: string;
	insight: string;
	permalink: string | null;
}

export interface MarketingManualMetricsInput {
	followers_total?: number;
	followers_delta?: number;
	reach?: number;
	impressions?: number;
	profile_visits?: number;
	likes?: number;
	comments?: number;
	saves?: number;
	shares?: number;
	dm_inquiries?: number;
	extra_notes?: string;
}

export interface MarketingWeeklyReport {
	id: string;
	week_label: string;
	period_start: string;
	period_end: string;
	channel: string;
	title: string;
	executive_summary: string;
	short_note: string;
	metrics: MarketingMetricsSnapshot;
	analysis_points: MarketingAnalysisPoint[];
	action_items: string[];
	top_content: MarketingContentHighlight[];
	data_source: string;
	llm_used: boolean;
	llm_model: string | null;
	custom_focus: string | null;
	status: MarketingReportStatus;
	executive_note: string | null;
	acknowledged_by: string | null;
	acknowledged_at: string | null;
	created_by: string;
	created_at: string;
	updated_at: string;
}

export interface MarketingReportListResponse {
	items: MarketingWeeklyReport[];
	total: number;
}

export interface MarketingScheduleStatus {
	enabled: boolean;
	weekday: string;
	hour_utc: number;
	wib_label: string;
	current_week_label: string;
	has_current_week_report: boolean;
}

export interface MarketingOverviewResponse {
	llm_configured: boolean;
	llm_model: string;
	instagram_connected: boolean;
	instagram_username: string | null;
	live_period_start: string;
	live_period_end: string;
	live_metrics: MarketingMetricsSnapshot;
	schedule: MarketingScheduleStatus;
	total_reports: number;
	unacknowledged_count: number;
	latest_report: MarketingWeeklyReport | null;
}

// ---------- Workplace Note Board ----------

export type WorkplaceNoteRole =
	| 'executive'
	| 'workers'
	| 'qa'
	| 'scout'
	| 'designer'
	| 'researcher'
	| 'marketing';

export type WorkplaceNoteColor = 'yellow' | 'blue' | 'teal' | 'green' | 'purple' | 'rose';

export interface WorkplaceNote {
	id: string;
	content: string;
	author_role: WorkplaceNoteRole;
	author_label: string;
	color: WorkplaceNoteColor;
	pinned: boolean;
	created_by_type: string;
	created_by_id: string;
	created_at: string;
	updated_at: string;
}

export interface WorkplaceNoteListResponse {
	items: WorkplaceNote[];
	total: number;
	max_board_slots: number;
}

// ---------- Telegram Bot Real-time Notifications ----------

export interface TelegramStatusResponse {
	configured: boolean;
	enabled: boolean;
	has_bot_token: boolean;
	bot_token_masked: string | null;
	bot_username: string | null;
	chat_ids: string[];
	notify_gates: string[];
	notify_workplace_notes: boolean;
	notify_instagram_publish: boolean;
	dashboard_base_url: string | null;
	has_db_overrides: boolean;
	last_sent_at: string | null;
	last_error: string | null;
	updated_at: string | null;
}

export interface UpdateTelegramConfigPayload {
	enabled?: boolean;
	bot_token?: string | null;
	clear_bot_token?: boolean;
	chat_ids?: string[];
	notify_gates?: string[];
	notify_workplace_notes?: boolean;
	notify_instagram_publish?: boolean;
	dashboard_base_url?: string | null;
}

export interface TelegramDetectedChat {
	chat_id: string;
	chat_type: string;
	title: string;
	username: string | null;
	last_message_preview: string | null;
}

export interface TelegramDetectChatsResponse {
	bot_username: string | null;
	bot_first_name: string | null;
	chats: TelegramDetectedChat[];
}

export interface TelegramTestResponse {
	ok: boolean;
	sent_count: number;
	bot_username: string | null;
	message: string;
}
