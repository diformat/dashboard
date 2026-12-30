import { ApiError, api, getStoredToken, setStoredToken } from '#lib/api.ts';
import type { MeResponse } from '#lib/types.ts';

class AuthStore {
	user = $state<MeResponse | null>(null);
	token = $state<string | null>(null);
	loading = $state(true);
	initialized = $state(false);

	private initPromise: Promise<void> | null = null;

	async init() {
		if (this.initialized) return;
		if (this.initPromise) return this.initPromise;
		this.initPromise = this._doInit();
		try {
			await this.initPromise;
		} finally {
			this.initPromise = null;
		}
	}

	private async _doInit() {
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
			const me = await api.me();
			if (getStoredToken() === existing) {
				this.user = me;
			}
		} catch (err) {
			const isAuth401 = err instanceof ApiError && err.status === 401;
			if (isAuth401 && getStoredToken() === existing) {
				setStoredToken(null);
				this.token = null;
				this.user = null;
			}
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
