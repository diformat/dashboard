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

export function formatIdr(amount: number | null | undefined): string {
	if (amount === null || amount === undefined || !Number.isFinite(amount)) return '—';
	return new Intl.NumberFormat('id-ID', {
		style: 'currency',
		currency: 'IDR',
		maximumFractionDigits: 0
	}).format(amount);
}

export const ORDER_STATUS_META: Record<
	string,
	{ label: string; shortLabel: string; description: string }
> = {
	intake_pending: {
		label: 'Intake Pending',
		shortLabel: 'Intake',
		description: 'Order baru masuk, menunggu ekstraksi panduan & quote.'
	},
	quoted: {
		label: 'Quoted',
		shortLabel: 'Quoted',
		description: 'Quote & panduan disetujui, siap susun outline.'
	},
	outline_approval: {
		label: 'Outline Approval',
		shortLabel: 'Outline',
		description: 'Outline ditahan sampai Eksekutif klik Approve.'
	},
	drafting: {
		label: 'Drafting',
		shortLabel: 'Drafting',
		description: 'Outline di-ACC, siap susun teks & build .docx.'
	},
	qa_review: {
		label: 'QA Review',
		shortLabel: 'QA',
		description: 'Hasil audit QA menunggu review Eksekutif.'
	},
	ready_to_send: {
		label: 'Ready to Send',
		shortLabel: 'Ready',
		description: 'Dokumen lolos QA, siap dikirim ke klien.'
	},
	completed_acc: {
		label: 'Selesai (ACC)',
		shortLabel: 'ACC',
		description: 'Order selesai & ACC klien. Siap masuk flywheel konten.'
	}
};

export const GATE_TYPE_META: Record<string, { label: string; badge: string }> = {
	order_quote: { label: 'Quote & Panduan', badge: 'ORDER QUOTE' },
	order_outline: { label: 'Approval Outline', badge: 'OUTLINE GATE' },
	order_qa: { label: 'QA Review', badge: 'QA GATE' },
	research_idea: { label: 'Ide Riset / Flywheel', badge: 'RESEARCH IDE' },
	carousel_publish: { label: 'Carousel IG Review', badge: 'IG REVIEW' }
};

export function toWaLink(rawPhone: string, message?: string): string {
	let digits = rawPhone.replace(/\D/g, '');
	if (digits.startsWith('0')) {
		digits = `62${digits.slice(1)}`;
	}
	const base = `https://wa.me/${digits}`;
	return message ? `${base}?text=${encodeURIComponent(message)}` : base;
}
