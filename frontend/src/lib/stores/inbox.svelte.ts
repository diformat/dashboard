import { api } from '#lib/api.ts';
import type { PermissionRequest } from '#lib/types.ts';

let pendingCount = $state(0);
let pendingItems = $state<PermissionRequest[]>([]);
let loading = $state(false);

export const inbox = {
	get pendingCount() {
		return pendingCount;
	},
	get pendingItems() {
		return pendingItems;
	},
	get loading() {
		return loading;
	},
	setPendingCount(count: number) {
		pendingCount = Math.max(0, count);
	},
	reset() {
		pendingCount = 0;
		pendingItems = [];
		loading = false;
	},
	async refresh() {
		loading = true;
		try {
			const res = await api.listPermissions({ status: 'pending' });
			pendingCount = res.pending_count;
			pendingItems = res.items;
		} catch {
			// Keep existing badge count on transient errors
		} finally {
			loading = false;
		}
	},
	async decideAndRefresh(id: string, decision: 'approve' | 'reject', note?: string) {
		const res = await api.decidePermission(id, decision, note);
		await this.refresh();
		return res;
	}
};
