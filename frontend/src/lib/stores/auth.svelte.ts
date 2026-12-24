import { api, getStoredToken, setStoredToken } from '#lib/api.ts';
import type { MeResponse } from '#lib/types.ts';

class AuthStore {
	user = $state<MeResponse | null>(null);
	token = $state<string | null>(null);
	loading = $state(true);
	initialized = $state(false);

	async init() {
		if (this.initialized) return;
		this.loading = true;
		const existing = getStoredToken();
		this.token = existing;
		if (!existing) {
			this.user = null;
			this.loading = false;
			this.initialized = true;
			return;
		}
		try {
			this.user = await api.me();
		} catch {
			setStoredToken(null);
			this.token = null;
			this.user = null;
		} finally {
			this.loading = false;
			this.initialized = true;
		}
	}

	async login(username: string, password: string) {
		const res = await api.login(username, password);
		setStoredToken(res.token);
		this.token = res.token;
		this.user = await api.me();
		this.initialized = true;
		this.loading = false;
	}

	logout() {
		setStoredToken(null);
		this.token = null;
		this.user = null;
	}
}

export const auth = new AuthStore();
