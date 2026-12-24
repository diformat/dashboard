export function formatBytes(bytes: number): string {
	if (!Number.isFinite(bytes) || bytes <= 0) return '0 B';
	const units = ['B', 'KB', 'MB', 'GB'];
	const i = Math.min(units.length - 1, Math.floor(Math.log(bytes) / Math.log(1024)));
	const value = bytes / Math.pow(1024, i);
	return `${value >= 10 || i === 0 ? value.toFixed(0) : value.toFixed(1)} ${units[i]}`;
}

export function formatRelativeTime(iso: string | null | undefined): string {
	if (!iso) return '—';
	const dt = new Date(iso);
	if (Number.isNaN(dt.getTime())) return '—';
	const diffMs = dt.getTime() - Date.now();
	const absSec = Math.round(Math.abs(diffMs) / 1000);
	const isFuture = diffMs > 0;

	if (absSec < 45) return isFuture ? 'sebentar lagi' : 'baru saja';
	const mins = Math.round(absSec / 60);
	if (mins < 60) return isFuture ? `${mins}m lagi` : `${mins}m lalu`;
	const hours = Math.round(mins / 60);
	if (hours < 24) return isFuture ? `${hours}j lagi` : `${hours}j lalu`;
	const days = Math.round(hours / 24);
	if (days < 30) return isFuture ? `${days}h lagi` : `${days}h lalu`;
	return formatShortDate(iso);
}

export function formatShortDate(iso: string | null | undefined): string {
	if (!iso) return '—';
	const dt = new Date(iso);
	if (Number.isNaN(dt.getTime())) return '—';
	return new Intl.DateTimeFormat('id-ID', {
		day: '2-digit',
		month: 'short',
		year: 'numeric',
		hour: '2-digit',
		minute: '2-digit'
	}).format(dt);
}

export function toLocalDatetimeInputValue(iso: string | null | undefined): string {
	if (!iso) return '';
	const dt = new Date(iso);
	if (Number.isNaN(dt.getTime())) return '';
	const pad = (n: number) => String(n).padStart(2, '0');
	return `${dt.getFullYear()}-${pad(dt.getMonth() + 1)}-${pad(dt.getDate())}T${pad(dt.getHours())}:${pad(dt.getMinutes())}`;
}

export function fromLocalDatetimeInputValue(val: string): string | null {
	if (!val.trim()) return null;
	const dt = new Date(val);
	if (Number.isNaN(dt.getTime())) return null;
	return dt.toISOString();
}

export function parseTagInput(raw: string): string[] {
	return raw
		.split(/[,\n]/)
		.map((s) => s.trim())
		.filter(Boolean);
}

export function normalizeHashtagsInput(raw: string): string[] {
	return raw
		.split(/[\s,\n]+/)
		.map((s) => s.trim())
		.filter(Boolean)
		.map((s) => (s.startsWith('#') ? s : `#${s}`));
}

export function isScheduleOverdue(scheduledAt: string | null, status: string): boolean {
	if (!scheduledAt || status !== 'ready') return false;
	const dt = new Date(scheduledAt);
	return !Number.isNaN(dt.getTime()) && dt.getTime() <= Date.now();
}

export async function copyToClipboard(text: string): Promise<boolean> {
	try {
		await navigator.clipboard.writeText(text);
		return true;
	} catch {
		try {
			const el = document.createElement('textarea');
			el.value = text;
			el.style.position = 'fixed';
			el.style.opacity = '0';
			document.body.appendChild(el);
			el.select();
			document.execCommand('copy');
			document.body.removeChild(el);
			return true;
		} catch {
			return false;
		}
	}
}
