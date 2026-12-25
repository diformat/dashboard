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
	| 'research:write';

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

export interface OrderDetail extends Order {
	activities: OrderActivity[];
	pending_permissions: PermissionRequest[];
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
	report_type?: ReportType;
	package_type?: PackageType;
	deadline_at?: string;
	status?: OrderStatus;
	raw_notes?: string;
	guideline_text?: string;
	extracted_guideline?: ExtractedGuideline;
	quote_estimate?: QuoteEstimate;
	wa_reply_draft?: string;
	outline?: OutlineChapter[];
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
	status: OrderStatus;
	report_type: ReportType;
	package_type: PackageType;
	deadline_at: string;
	estimated_total_idr: number | null;
	has_docx: boolean;
	updated_at: string;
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
	| 'carousel_publish';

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
