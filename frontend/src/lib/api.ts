import { PUBLIC_API_BASE_URL } from '$app/env/public';
import type {
	ApiKey,
	ApiScope,
	ApplyScoutToOrderResponse,
	CarouselDetail,
	CarouselListResponse,
	CompanyScrapeRequest,
	CreateApiKeyResponse,
	CreateResearchIdeaPayload,
	CreateScoutRequestPayload,
	InstagramConfigSummary,
	InstagramConnection,
	InstagramPreflightResponse,
	InstagramStatusResponse,
	LoginResponse,
	ManualConnectInstagramResponse,
	MarketingOverviewResponse,
	MarketingReportListResponse,
	MarketingReportStatus,
	MarketingWeeklyReport,
	MeResponse,
	OrderDetail,
	OrderListResponse,
	OrderPricingConfigResponse,
	OrderScoutRequestPayload,
	OrderStatsResponse,
	PermissionListResponse,
	PermissionRequest,
	PublicOrderCreateResponse,
	PublicOrderStatusResponse,
	PublicPricingResponse,
	ResearchIdea,
	ResearchListResponse,
	ScoutRequestListResponse,
	ScoutStatsResponse,
	StartInstagramOAuthResponse,
	StatsResponse,
	SubmitScoutResultPayload,
	TelegramDetectChatsResponse,
	TelegramStatusResponse,
	TelegramTestResponse,
	TransitionOrderStatePayload,
	UpdateCarouselPayload,
	UpdateInstagramConfigPayload,
	UpdateOrderPayload,
	UpdateOrderPricingConfigPayload,
	UpdateResearchIdeaPayload,
	UpdateTelegramConfigPayload,
	WorkplaceNote,
	WorkplaceNoteColor,
	WorkplaceNoteListResponse,
	WorkplaceNoteRole
} from './types.ts';

const API_BASE_OVERRIDE_KEY = 'diformat_api_base_url';
const TOKEN_KEY = 'diformat_auth_token';

export class ApiError extends Error {
	status: number;
	code: string;

	constructor(status: number, code: string, message: string) {
		super(message);
		this.name = 'ApiError';
		this.status = status;
		this.code = code;
	}
}

export const DEFAULT_API_BASE_URL = 'https://api.diformat.id';
const LEGACY_API_HOSTS = ['api.diformat.whyfren.hackclub.app'];

export function getApiBaseUrl(): string {
	if (typeof window !== 'undefined') {
		const override = localStorage.getItem(API_BASE_OVERRIDE_KEY)?.trim();
		if (override) {
			if (override === 'same-origin' || override === '/') return '';
			const lower = override.toLowerCase();
			if (LEGACY_API_HOSTS.some((host) => lower.includes(host))) {
				localStorage.setItem(API_BASE_OVERRIDE_KEY, DEFAULT_API_BASE_URL);
				return DEFAULT_API_BASE_URL;
			}
			return override.replace(/\/+$/, '');
		}
	}
	const configured = PUBLIC_API_BASE_URL?.trim();
	if (configured === 'same-origin' || configured === '/') return '';
	if (configured) return configured.replace(/\/+$/, '');
	return DEFAULT_API_BASE_URL;
}

export function getDisplayApiBaseUrl(): string {
	const base = getApiBaseUrl();
	if (base) return base;
	if (typeof window !== 'undefined') return window.location.origin;
	return DEFAULT_API_BASE_URL;
}

export function setApiBaseUrlOverride(url: string) {
	if (typeof window === 'undefined') return;
	const cleaned = url.trim().replace(/\/+$/, '');
	if (!cleaned) {
		localStorage.removeItem(API_BASE_OVERRIDE_KEY);
	} else {
		localStorage.setItem(API_BASE_OVERRIDE_KEY, cleaned);
	}
}

export function getStoredToken(): string | null {
	if (typeof window === 'undefined') return null;
	return localStorage.getItem(TOKEN_KEY);
}

export function setStoredToken(token: string | null) {
	if (typeof window === 'undefined') return;
	if (token) {
		localStorage.setItem(TOKEN_KEY, token);
	} else {
		localStorage.removeItem(TOKEN_KEY);
	}
}

function handleUnauthorized() {
	if (typeof window === 'undefined') return;
	setStoredToken(null);
	const p = window.location.pathname;
	if (!p.startsWith('/login') && p !== '/order' && !p.startsWith('/order/')) {
		window.location.assign('/login');
	}
}

async function request<T>(
	path: string,
	options: RequestInit = {},
	requireAuth = true,
	redirectOn401 = true
): Promise<T> {
	const base = getApiBaseUrl();
	const headers = new Headers(options.headers);

	if (requireAuth) {
		const token = getStoredToken();
		if (token) {
			headers.set('Authorization', `Bearer ${token}`);
		}
	}

	if (options.body && !(options.body instanceof FormData) && !headers.has('Content-Type')) {
		headers.set('Content-Type', 'application/json');
	}

	const response = await fetch(`${base}${path}`, {
		...options,
		headers
	});

	if (response.status === 401 && requireAuth && redirectOn401) {
		handleUnauthorized();
	}

	if (response.status === 204) {
		return undefined as T;
	}

	const text = await response.text();
	let data: unknown = null;
	let jsonParseFailed = false;
	if (text) {
		try {
			data = JSON.parse(text);
		} catch {
			data = null;
			jsonParseFailed = true;
		}
	}

	if (!response.ok) {
		const errObj = (data as { error?: { code?: string; message?: string } } | null)?.error;
		throw new ApiError(
			response.status,
			errObj?.code ?? 'http_error',
			errObj?.message ?? `Request failed (${response.status})`
		);
	}

	if (jsonParseFailed) {
		throw new ApiError(
			response.status,
			'invalid_json',
			'Respons server bukan JSON yang valid'
		);
	}

	return data as T;
}

export const api = {
	health: () =>
		request<{ status: string; storage_backend: string; version: string }>(
			'/health',
			{},
			false
		),

	login: (username: string, password: string) =>
		request<LoginResponse>(
			'/api/v1/auth/login',
			{
				method: 'POST',
				body: JSON.stringify({ username, password })
			},
			false
		),

	me: () => request<MeResponse>('/api/v1/auth/me'),

	changePassword: (current_password: string, new_password: string) =>
		request<{ message: string }>(
			'/api/v1/auth/change-password',
			{
				method: 'POST',
				body: JSON.stringify({ current_password, new_password })
			},
			true,
			false
		),

	stats: () => request<StatsResponse>('/api/v1/stats'),

	listCarousels: (params: {
		status?: string;
		q?: string;
		category?: string;
		tag?: string;
		due_before?: string;
		sort?: string;
		limit?: number;
		offset?: number;
	} = {}) => {
		const sp = new URLSearchParams();
		if (params.status) sp.set('status', params.status);
		if (params.q) sp.set('q', params.q);
		if (params.category) sp.set('category', params.category);
		if (params.tag) sp.set('tag', params.tag);
		if (params.due_before) sp.set('due_before', params.due_before);
		if (params.sort) sp.set('sort', params.sort);
		if (params.limit) sp.set('limit', String(params.limit));
		if (params.offset) sp.set('offset', String(params.offset));
		const qs = sp.toString();
		return request<CarouselListResponse>(`/api/v1/carousels${qs ? `?${qs}` : ''}`);
	},

	getCarousel: (id: string) => request<CarouselDetail>(`/api/v1/carousels/${id}`),

	createCarouselMultipart: (formData: FormData) =>
		request<CarouselDetail>('/api/v1/carousels', {
			method: 'POST',
			body: formData
		}),

	updateCarousel: (id: string, payload: UpdateCarouselPayload) =>
		request<CarouselDetail>(`/api/v1/carousels/${id}`, {
			method: 'PATCH',
			body: JSON.stringify(payload)
		}),

	deleteCarousel: (id: string) =>
		request<void>(`/api/v1/carousels/${id}`, {
			method: 'DELETE'
		}),

	addSlides: (id: string, files: File[]) => {
		const fd = new FormData();
		for (const file of files) {
			fd.append('slides', file);
		}
		return request<CarouselDetail>(`/api/v1/carousels/${id}/slides`, {
			method: 'POST',
			body: fd
		});
	},

	updateSlideAlt: (carouselId: string, slideId: string, alt_text: string) =>
		request<CarouselDetail>(`/api/v1/carousels/${carouselId}/slides/${slideId}`, {
			method: 'PATCH',
			body: JSON.stringify({ alt_text })
		}),

	reorderSlides: (carouselId: string, slide_ids: string[]) =>
		request<CarouselDetail>(`/api/v1/carousels/${carouselId}/slides/reorder`, {
			method: 'PUT',
			body: JSON.stringify({ slide_ids })
		}),

	deleteSlide: (carouselId: string, slideId: string) =>
		request<CarouselDetail>(`/api/v1/carousels/${carouselId}/slides/${slideId}`, {
			method: 'DELETE'
		}),

	unlockCarousel: (id: string) =>
		request<CarouselDetail>(`/api/v1/carousels/${id}/unlock`, {
			method: 'POST'
		}),

	listApiKeys: () => request<ApiKey[]>('/api/v1/api-keys'),

	createApiKey: (payload: { name: string; scopes: ApiScope[]; expires_in_days?: number | null }) =>
		request<CreateApiKeyResponse>('/api/v1/api-keys', {
			method: 'POST',
			body: JSON.stringify(payload)
		}),

	revokeApiKey: (id: string) =>
		request<void>(`/api/v1/api-keys/${id}`, {
			method: 'DELETE'
		}),

	// ---------- Public Client Intake ----------
	publicOrderPricing: () =>
		request<PublicPricingResponse>('/api/v1/public/pricing', { method: 'GET' }, false),

	publicCreateOrder: (formData: FormData) =>
		request<PublicOrderCreateResponse>(
			'/api/v1/public/orders',
			{
				method: 'POST',
				body: formData
			},
			false
		),

	publicOrderStatus: (orderCode: string, phone: string) =>
		request<PublicOrderStatusResponse>(
			`/api/v1/public/orders/${encodeURIComponent(orderCode.trim())}`,
			{
				method: 'POST',
				body: JSON.stringify({ phone: phone.trim() })
			},
			false
		),

	// ---------- Orders & Document Production ----------
	ordersStats: () => request<OrderStatsResponse>('/api/v1/orders/stats'),

	getOrderPricingConfig: () => request<OrderPricingConfigResponse>('/api/v1/orders/pricing-config'),

	updateOrderPricingConfig: (payload: UpdateOrderPricingConfigPayload) =>
		request<OrderPricingConfigResponse>('/api/v1/orders/pricing-config', {
			method: 'PUT',
			body: JSON.stringify(payload)
		}),

	listOrders: (
		params: {
			status?: string;
			report_type?: string;
			q?: string;
			sort?: string;
			limit?: number;
			offset?: number;
		} = {}
	) => {
		const sp = new URLSearchParams();
		if (params.status) sp.set('status', params.status);
		if (params.report_type) sp.set('report_type', params.report_type);
		if (params.q) sp.set('q', params.q);
		if (params.sort) sp.set('sort', params.sort);
		if (params.limit) sp.set('limit', String(params.limit));
		if (params.offset) sp.set('offset', String(params.offset));
		const qs = sp.toString();
		return request<OrderListResponse>(`/api/v1/orders${qs ? `?${qs}` : ''}`);
	},

	createOrder: (formData: FormData) =>
		request<OrderDetail>('/api/v1/orders', {
			method: 'POST',
			body: formData
		}),

	getOrder: (id: string) => request<OrderDetail>(`/api/v1/orders/${id}`),

	updateOrder: (id: string, payload: UpdateOrderPayload) =>
		request<OrderDetail>(`/api/v1/orders/${id}`, {
			method: 'PATCH',
			body: JSON.stringify(payload)
		}),

	deleteOrder: (id: string) =>
		request<void>(`/api/v1/orders/${id}`, {
			method: 'DELETE'
		}),

	addOrderFiles: (id: string, formData: FormData) =>
		request<OrderDetail>(`/api/v1/orders/${id}/files`, {
			method: 'POST',
			body: formData
		}),

	replaceOrderFile: (orderId: string, fileId: string, file: File, fileKind?: string) => {
		const fd = new FormData();
		if (fileKind) fd.set('file_kind', fileKind);
		fd.append('file', file);
		return request<OrderDetail>(`/api/v1/orders/${orderId}/files/${fileId}`, {
			method: 'PUT',
			body: fd
		});
	},

	deleteOrderFile: (orderId: string, fileId: string) =>
		request<OrderDetail>(`/api/v1/orders/${orderId}/files/${fileId}`, {
			method: 'DELETE'
		}),

	transitionOrderState: (orderId: string, payload: TransitionOrderStatePayload) =>
		request<OrderDetail>(`/api/v1/orders/${orderId}/state`, {
			method: 'POST',
			body: JSON.stringify(payload)
		}),

	runOrderExtractQuote: (id: string) =>
		request<OrderDetail>(`/api/v1/orders/${id}/agents/extract-quote`, {
			method: 'POST'
		}),

	runOrderGenerateOutline: (id: string) =>
		request<OrderDetail>(`/api/v1/orders/${id}/agents/generate-outline`, {
			method: 'POST'
		}),

	runOrderBuildDocx: (id: string) =>
		request<OrderDetail>(`/api/v1/orders/${id}/agents/build-docx`, {
			method: 'POST'
		}),

	downloadOrderDocxBlob: async (id: string): Promise<{ blob: Blob; filename: string }> => {
		const base = getApiBaseUrl();
		const token = getStoredToken();
		const headers = new Headers();
		if (token) {
			headers.set('Authorization', `Bearer ${token}`);
		}
		const response = await fetch(`${base}/api/v1/orders/${id}/docx`, { headers });
		if (response.status === 401) {
			handleUnauthorized();
		}
		if (!response.ok) {
			const text = await response.text();
			let msg = `Download gagal (${response.status})`;
			try {
				const parsed = JSON.parse(text) as { error?: { message?: string } };
				if (parsed?.error?.message) msg = parsed.error.message;
			} catch {
				// fallback message
			}
			throw new ApiError(response.status, 'download_failed', msg);
		}
		const disp = response.headers.get('content-disposition') ?? '';
		const match = disp.match(/filename="?([^";]+)"?/i);
		const filename = match?.[1] ?? 'laporan-diformat.docx';
		const blob = await response.blob();
		return { blob, filename };
	},

	downloadOrderRevisionDocxBlob: async (
		orderId: string,
		revisionId: string
	): Promise<{ blob: Blob; filename: string }> => {
		const base = getApiBaseUrl();
		const token = getStoredToken();
		const headers = new Headers();
		if (token) {
			headers.set('Authorization', `Bearer ${token}`);
		}
		const response = await fetch(
			`${base}/api/v1/orders/${orderId}/revisions/${revisionId}/docx`,
			{ headers }
		);
		if (response.status === 401) {
			handleUnauthorized();
		}
		if (!response.ok) {
			const text = await response.text();
			let msg = `Download gagal (${response.status})`;
			try {
				const parsed = JSON.parse(text) as { error?: { message?: string } };
				if (parsed?.error?.message) msg = parsed.error.message;
			} catch {
				// fallback message
			}
			throw new ApiError(response.status, 'download_failed', msg);
		}
		const disp = response.headers.get('content-disposition') ?? '';
		const match = disp.match(/filename="?([^";]+)"?/i);
		const filename = match?.[1] ?? 'revisi-laporan-diformat.docx';
		const blob = await response.blob();
		return { blob, filename };
	},

	runOrderQa: (id: string) =>
		request<OrderDetail>(`/api/v1/orders/${id}/agents/run-qa`, {
			method: 'POST'
		}),

	triggerOrderFlywheel: (id: string) =>
		request<ResearchIdea>(`/api/v1/orders/${id}/flywheel`, {
			method: 'POST'
		}),

	// ---------- Unified Inbox Permission ----------
	listPermissions: (params: { status?: string; gate_type?: string } = {}) => {
		const sp = new URLSearchParams();
		if (params.status) sp.set('status', params.status);
		if (params.gate_type) sp.set('gate_type', params.gate_type);
		const qs = sp.toString();
		return request<PermissionListResponse>(`/api/v1/permissions${qs ? `?${qs}` : ''}`);
	},

	decidePermission: (id: string, decision: 'approve' | 'reject', note?: string) =>
		request<PermissionRequest>(`/api/v1/permissions/${id}/decide`, {
			method: 'POST',
			body: JSON.stringify({ decision, note: note?.trim() || undefined })
		}),

	// ---------- Research & Ide ----------
	listResearchIdeas: (params: { status?: string; idea_type?: string; q?: string } = {}) => {
		const sp = new URLSearchParams();
		if (params.status) sp.set('status', params.status);
		if (params.idea_type) sp.set('idea_type', params.idea_type);
		if (params.q) sp.set('q', params.q);
		const qs = sp.toString();
		return request<ResearchListResponse>(`/api/v1/research${qs ? `?${qs}` : ''}`);
	},

	createResearchIdea: (payload: CreateResearchIdeaPayload) =>
		request<ResearchIdea>('/api/v1/research', {
			method: 'POST',
			body: JSON.stringify(payload)
		}),

	updateResearchIdea: (id: string, payload: UpdateResearchIdeaPayload) =>
		request<ResearchIdea>(`/api/v1/research/${id}`, {
			method: 'PATCH',
			body: JSON.stringify(payload)
		}),

	deleteResearchIdea: (id: string) =>
		request<void>(`/api/v1/research/${id}`, {
			method: 'DELETE'
		}),

	promoteResearchIdea: (id: string) =>
		request<CarouselDetail>(`/api/v1/research/${id}/promote`, {
			method: 'POST'
		}),

	// ---------- Slide Raw Proxy & In-Place Replace (Client JPEG Conversion) ----------
	getSlideRawBlob: async (carouselId: string, slideId: string): Promise<Blob> => {
		const base = getApiBaseUrl();
		const token = getStoredToken();
		const headers = new Headers();
		if (token) {
			headers.set('Authorization', `Bearer ${token}`);
		}
		const response = await fetch(`${base}/api/v1/carousels/${carouselId}/slides/${slideId}/raw`, {
			headers
		});
		if (response.status === 401) {
			handleUnauthorized();
		}
		if (!response.ok) {
			throw new ApiError(
				response.status,
				'slide_raw_failed',
				`Gagal mengambil file slide (${response.status})`
			);
		}
		return response.blob();
	},

	replaceSlideFile: (carouselId: string, slideId: string, file: File) => {
		const fd = new FormData();
		fd.append('file', file);
		return request<CarouselDetail>(`/api/v1/carousels/${carouselId}/slides/${slideId}/file`, {
			method: 'PUT',
			body: fd
		});
	},

	// ---------- Instagram API with Unified Login (Meta 2026) ----------
	getInstagramStatus: (includeQuota = true) =>
		request<InstagramStatusResponse>(
			`/api/v1/integrations/instagram/status?include_quota=${includeQuota ? 'true' : 'false'}`
		),

	updateInstagramConfig: (payload: UpdateInstagramConfigPayload) =>
		request<InstagramConfigSummary>('/api/v1/integrations/instagram/config', {
			method: 'PUT',
			body: JSON.stringify(payload)
		}),

	startInstagramOAuth: (payload: { return_url?: string; rerequest?: boolean } = {}) =>
		request<StartInstagramOAuthResponse>('/api/v1/integrations/instagram/oauth/start', {
			method: 'POST',
			body: JSON.stringify(payload)
		}),

	manualConnectInstagram: (payload: {
		access_token: string;
		config_id?: string;
		preferred_ig_account_id?: string;
	}) =>
		request<ManualConnectInstagramResponse>('/api/v1/integrations/instagram/manual-connect', {
			method: 'POST',
			body: JSON.stringify(payload)
		}),

	selectInstagramAccount: (connection_id: string) =>
		request<InstagramConnection>('/api/v1/integrations/instagram/select-account', {
			method: 'POST',
			body: JSON.stringify({ connection_id })
		}),

	verifyInstagramConnection: (id: string) =>
		request<InstagramStatusResponse>(`/api/v1/integrations/instagram/connections/${id}/verify`, {
			method: 'POST'
		}),

	subscribeInstagramWebhooks: (id: string, fields?: string[]) =>
		request<InstagramConnection>(
			`/api/v1/integrations/instagram/connections/${id}/subscribe-webhooks`,
			{
				method: 'POST',
				body: JSON.stringify(fields ? { fields } : {})
			}
		),

	deleteInstagramConnection: (id: string) =>
		request<void>(`/api/v1/integrations/instagram/connections/${id}`, {
			method: 'DELETE'
		}),

	getCarouselInstagramPreflight: (carouselId: string) =>
		request<InstagramPreflightResponse>(`/api/v1/carousels/${carouselId}/instagram-preflight`),

	publishCarouselNow: (carouselId: string, checkQuota = true, asyncMode = true) =>
		request<CarouselDetail>(`/api/v1/carousels/${carouselId}/publish-now`, {
			method: 'POST',
			body: JSON.stringify({ check_quota: checkQuota, async_mode: asyncMode })
		}),

	// ---------- Divisi Marketing — Weekly Reports & LLM Analytics ----------
	getMarketingOverview: () => request<MarketingOverviewResponse>('/api/v1/marketing/overview'),

	listMarketingReports: (params: { channel?: string; status?: string; limit?: number } = {}) => {
		const sp = new URLSearchParams();
		if (params.channel) sp.set('channel', params.channel);
		if (params.status) sp.set('status', params.status);
		if (params.limit) sp.set('limit', String(params.limit));
		const qs = sp.toString();
		return request<MarketingReportListResponse>(`/api/v1/marketing/reports${qs ? `?${qs}` : ''}`);
	},

	getMarketingReport: (id: string) =>
		request<MarketingWeeklyReport>(`/api/v1/marketing/reports/${id}`),

	generateMarketingReport: (
		payload: {
			period_start?: string;
			period_end?: string;
			channel?: string;
			custom_focus?: string;
			manual_metrics?: Record<string, unknown>;
			notify_inbox?: boolean;
		} = {}
	) =>
		request<MarketingWeeklyReport>('/api/v1/marketing/reports/generate', {
			method: 'POST',
			body: JSON.stringify(payload)
		}),

	updateMarketingReport: (
		id: string,
		payload: {
			status?: MarketingReportStatus;
			executive_note?: string | null;
			short_note?: string;
		}
	) =>
		request<MarketingWeeklyReport>(`/api/v1/marketing/reports/${id}`, {
			method: 'PATCH',
			body: JSON.stringify(payload)
		}),

	deleteMarketingReport: (id: string) =>
		request<void>(`/api/v1/marketing/reports/${id}`, {
			method: 'DELETE'
		}),

	// ---------- Workplace Note Board (all roles) ----------
	listWorkplaceNotes: (limit = 8) =>
		request<WorkplaceNoteListResponse>(`/api/v1/workplace/notes?limit=${limit}`),

	createWorkplaceNote: (payload: {
		content: string;
		author_role?: WorkplaceNoteRole;
		author_label?: string;
		color?: WorkplaceNoteColor;
	}) =>
		request<WorkplaceNote>('/api/v1/workplace/notes', {
			method: 'POST',
			body: JSON.stringify(payload)
		}),

	updateWorkplaceNote: (
		id: string,
		payload: {
			content?: string;
			author_role?: WorkplaceNoteRole;
			author_label?: string;
			color?: WorkplaceNoteColor;
			pinned?: boolean;
		}
	) =>
		request<WorkplaceNote>(`/api/v1/workplace/notes/${id}`, {
			method: 'PATCH',
			body: JSON.stringify(payload)
		}),

	deleteWorkplaceNote: (id: string) =>
		request<void>(`/api/v1/workplace/notes/${id}`, {
			method: 'DELETE'
		}),

	// ---------- Telegram Bot Real-time Notifications ----------
	getTelegramStatus: () => request<TelegramStatusResponse>('/api/v1/integrations/telegram/status'),

	updateTelegramConfig: (payload: UpdateTelegramConfigPayload) =>
		request<TelegramStatusResponse>('/api/v1/integrations/telegram/config', {
			method: 'PUT',
			body: JSON.stringify(payload)
		}),

	detectTelegramChats: (payload: { bot_token?: string } = {}) =>
		request<TelegramDetectChatsResponse>('/api/v1/integrations/telegram/detect-chats', {
			method: 'POST',
			body: JSON.stringify(payload)
		}),

	sendTelegramTest: (payload: { chat_id?: string; message?: string } = {}) =>
		request<TelegramTestResponse>('/api/v1/integrations/telegram/test', {
			method: 'POST',
			body: JSON.stringify(payload)
		}),

	// ---------- Divisi Scout (Company Intel & Scraper) ----------
	scoutStats: () => request<ScoutStatsResponse>('/api/v1/scout/stats'),

	listScoutRequests: (
		params: { status?: string; order_id?: string; q?: string; limit?: number; offset?: number } = {}
	) => {
		const sp = new URLSearchParams();
		if (params.status) sp.set('status', params.status);
		if (params.order_id) sp.set('order_id', params.order_id);
		if (params.q) sp.set('q', params.q);
		if (params.limit !== undefined) sp.set('limit', String(params.limit));
		if (params.offset !== undefined) sp.set('offset', String(params.offset));
		const qs = sp.toString();
		return request<ScoutRequestListResponse>(`/api/v1/scout/requests${qs ? `?${qs}` : ''}`);
	},

	getScoutRequest: (id: string) => request<CompanyScrapeRequest>(`/api/v1/scout/requests/${id}`),

	createScoutRequest: (payload: CreateScoutRequestPayload) =>
		request<CompanyScrapeRequest>('/api/v1/scout/requests', {
			method: 'POST',
			body: JSON.stringify(payload)
		}),

	requestOrderCompanyScout: (orderId: string, payload: OrderScoutRequestPayload) =>
		request<CompanyScrapeRequest>(`/api/v1/orders/${orderId}/scout-company`, {
			method: 'POST',
			body: JSON.stringify(payload)
		}),

	listOrderScoutRequests: (orderId: string) =>
		request<ScoutRequestListResponse>(`/api/v1/orders/${orderId}/scout-requests`),

	runScoutRequest: (id: string) =>
		request<CompanyScrapeRequest>(`/api/v1/scout/requests/${id}/run`, {
			method: 'POST'
		}),

	submitScoutResult: (id: string, payload: SubmitScoutResultPayload) =>
		request<CompanyScrapeRequest>(`/api/v1/scout/requests/${id}/submit`, {
			method: 'POST',
			body: JSON.stringify(payload)
		}),

	applyScoutToOrder: (id: string) =>
		request<ApplyScoutToOrderResponse>(`/api/v1/scout/requests/${id}/apply-to-order`, {
			method: 'POST'
		}),

	deleteScoutRequest: (id: string) =>
		request<void>(`/api/v1/scout/requests/${id}`, {
			method: 'DELETE'
		})
};
