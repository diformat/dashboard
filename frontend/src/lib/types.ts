export type CarouselStatus =
	| 'draft'
	| 'in_review'
	| 'ready'
	| 'publishing'
	| 'published'
	| 'failed'
	| 'archived';

export type AspectRatio = '4:5' | '1:1';

export type ApiScope = 'carousels:read' | 'carousels:write' | 'carousels:publish';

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
