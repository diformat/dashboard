import { defineEnvVars } from '@sveltejs/kit/env';

export const variables = defineEnvVars({
	PUBLIC_API_BASE_URL: {
		public: true,
		static: true,
		schema: (value) => value?.trim() || 'https://api.diformat.id',
		description: 'Base URL for the diformat.id Rust Axum backend API'
	}
});
