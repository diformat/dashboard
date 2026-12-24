import { PUBLIC_API_BASE_URL } from '$app/env/public';
import type {
	ApiKey,
	ApiScope,
	CarouselDetail,
	CarouselListResponse,
	CreateApiKeyResponse,
	LoginResponse,
	MeResponse,
	StatsResponse,
	UpdateCarouselPayload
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

export function getApiBaseUrl(): string {
	if (typeof window !== 'undefined') {
		const override = localStorage.getItem(API_BASE_OVERRIDE_KEY)?.trim();
		if (override) return override.replace(/\/+$/, '');
	}
	const configured = PUBLIC_API_BASE_URL?.trim();
	if (configured) return configured.replace(/\/+$/, '');
	return 'http://localhost:8080';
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

async function request<T>(
	path: string,
	options: RequestInit = {},
	requireAuth = true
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

	if (response.status === 401 && requireAuth && typeof window !== 'undefined') {
		setStoredToken(null);
		if (!window.location.pathname.startsWith('/login')) {
			window.location.assign('/login');
		}
	}

	if (response.status === 204) {
		return undefined as T;
	}

	const text = await response.text();
	let data: unknown = null;
	if (text) {
		try {
			data = JSON.parse(text);
		} catch {
			data = null;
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
		request<{ message: string }>('/api/v1/auth/change-password', {
			method: 'POST',
			body: JSON.stringify({ current_password, new_password })
		}),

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
		})
};
