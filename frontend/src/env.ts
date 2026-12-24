import { defineEnvVars } from '@sveltejs/kit/env';

export const variables = defineEnvVars({
	PUBLIC_API_BASE_URL: {
		public: true,
		static: true,
		schema: (value) => value?.trim() || 'http://localhost:8080',
		description: 'Base URL for the diformat.id Rust Axum backend API'
	}
});
