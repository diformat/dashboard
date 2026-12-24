export interface ToastItem {
	id: number;
	kind: 'success' | 'error' | 'info';
	message: string;
}

class ToastStore {
	items = $state<ToastItem[]>([]);
	private seq = 1;

	push(message: string, kind: 'success' | 'error' | 'info' = 'info', durationMs = 3400) {
		const id = this.seq++;
		this.items = [...this.items, { id, kind, message }];
		setTimeout(() => {
			this.dismiss(id);
		}, durationMs);
	}

	success(message: string) {
		this.push(message, 'success');
	}

	error(message: string) {
		this.push(message, 'error', 4800);
	}

	dismiss(id: number) {
		this.items = this.items.filter((t) => t.id !== id);
	}
}

export const toast = new ToastStore();
