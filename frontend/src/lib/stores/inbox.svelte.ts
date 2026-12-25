import { api } from '#lib/api.ts';

let pendingCount = $state(0);
let loading = $state(false);

export const inbox = {
	get pendingCount() {
		return pendingCount;
	},
	get loading() {
		return loading;
	},
	setPendingCount(count: number) {
		pendingCount = Math.max(0, count);
	},
	async refresh() {
		loading = true;
		try {
			const res = await api.listPermissions({ status: 'pending' });
			pendingCount = res.pending_count;
		} catch {
			// Keep existing badge count on transient errors
		} finally {
			loading = false;
		}
	}
};
