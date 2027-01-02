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

export const GATE_TYPE_META: Record<
	string,
	{ label: string; badge: string; team: 'Workers' | 'QA' | 'Researcher' | 'Designer' | 'Marketing' }
> = {
	order_quote: { label: 'Estimasi & Panduan', badge: 'WORKERS · QUOTE', team: 'Workers' },
	order_outline: { label: 'Izin Outline (.docx)', badge: 'WORKERS · OUTLINE', team: 'Workers' },
	order_qa: { label: 'Audit Dokumen Jadi', badge: 'QA · DOKUMEN', team: 'QA' },
	research_idea: { label: 'Setoran Ide Riset', badge: 'RESEARCHER', team: 'Researcher' },
	carousel_publish: { label: 'Setoran Carousel IG', badge: 'DESIGNER', team: 'Designer' },
	marketing_weekly_report: {
		label: 'Laporan Mingguan Marketing',
		badge: 'MARKETING · WEEKLY',
		team: 'Marketing'
	}
};

export function formatReporterName(createdBy: string, gateType?: string): string {
	const raw = createdBy.trim();
	const lower = raw.toLowerCase();
	if (lower === 'agent:guideline-quote' || (gateType === 'order_quote' && lower.startsWith('agent:'))) {
		return 'Workers · Estimator';
	}
	if (lower === 'agent:outline' || (gateType === 'order_outline' && lower.startsWith('agent:'))) {
		return 'Workers · Penyusun';
	}
	if (lower === 'agent:qa' || (gateType === 'order_qa' && lower.startsWith('agent:'))) {
		return 'QA · Reviewer Dokumen';
	}
	if (
		lower === 'agent:marketing-weekly' ||
		(gateType === 'marketing_weekly_report' && lower.startsWith('agent:'))
	) {
		return 'Marketing · Analis Mingguan';
	}
	if (
		lower === 'agent:flywheel-anonymizer' ||
		(gateType === 'research_idea' && lower.startsWith('agent:'))
	) {
		return 'Researcher';
	}
	if (gateType === 'carousel_publish' && (lower.startsWith('agent:') || lower === 'admin' || lower.startsWith('admin:'))) {
		return 'Designer';
	}
	if (lower === 'client:public-intake') {
		return 'Klien (Form Publik)';
	}
	if (lower.startsWith('admin:')) {
		return 'Executive';
	}
	return raw || 'Tim diformat.id';
}

export function permissionEntityHref(entityType: string, entityId: string): string {
	if (entityType === 'order') return `/orders/${entityId}`;
	if (entityType === 'carousel') return `/carousels/${entityId}`;
	if (entityType === 'marketing_report') return `/marketing?report=${encodeURIComponent(entityId)}`;
	return '/research';
}

export const WA_LINK_MAX_ENCODED_LEN = 1800;

export function isWaLinkTooLong(message?: string): boolean {
	if (!message) return false;
	return encodeURIComponent(message).length > WA_LINK_MAX_ENCODED_LEN;
}

export function toWaLink(rawPhone: string, message?: string): string {
	let digits = rawPhone.replace(/\D/g, '');
	if (digits.startsWith('00')) {
		digits = digits.slice(2);
	}
	if (digits.startsWith('620')) {
		digits = `62${digits.slice(3)}`;
	} else if (digits.startsWith('0')) {
		digits = `62${digits.slice(1)}`;
	} else if (digits.startsWith('8')) {
		digits = `62${digits}`;
	}
	if (!digits) return '';
	const base = `https://wa.me/${digits}`;
	if (!message) return base;
	let safeMsg = message;
	let encoded = encodeURIComponent(safeMsg);
	if (encoded.length > WA_LINK_MAX_ENCODED_LEN) {
		const suffix = '…';
		const chars = Array.from(safeMsg);
		let lo = 0;
		let hi = chars.length;
		while (lo < hi) {
			const mid = Math.ceil((lo + hi) / 2);
			const candidate = chars.slice(0, mid).join('') + suffix;
			if (encodeURIComponent(candidate).length <= WA_LINK_MAX_ENCODED_LEN) {
				lo = mid;
			} else {
				hi = mid - 1;
			}
		}
		safeMsg = chars.slice(0, lo).join('') + suffix;
		encoded = encodeURIComponent(safeMsg);
	}
	return `${base}?text=${encoded}`;
}

function normalizeWaItemKey(s: string): string {
	return s
		.toLowerCase()
		.replace(/[^\p{L}\p{N}\s]/gu, '')
		.replace(/\s+/g, ' ')
		.trim();
}

function humanizePlaceholderKey(raw: string): string {
	let text = raw.trim();
	const techPrefixes = ['narasi.', 'field.', 'var.', 'text.', 'data.', 'isi.', 'teks.'];
	for (const prefix of techPrefixes) {
		if (text.length > prefix.length && text.slice(0, prefix.length).toLowerCase() === prefix) {
			const rest = text.slice(prefix.length).trim();
			if (rest) {
				text = rest;
				break;
			}
		}
	}
	return text.replace(/[._]/g, ' ').replace(/\s+/g, ' ').trim();
}

function stripLeadingConfirmMarker(raw: string): string {
	const trimmed = raw.trim();
	const marker = '[PERLU KONFIRMASI KLIEN';
	if (trimmed.slice(0, marker.length).toUpperCase() === marker) {
		let after = trimmed.slice(marker.length).trimStart();
		if (after.startsWith(':')) {
			after = after.slice(1).trim();
		}
		if (after.endsWith(']')) {
			after = after.slice(0, -1).trim();
		}
		return after;
	}
	return trimmed;
}

export function humanizeClientItemText(raw: string): string {
	let working = stripLeadingConfirmMarker(raw);

	if (working.startsWith('{{')) {
		const closeIdx = working.indexOf('}}');
		if (closeIdx !== -1) {
			const afterRaw = working.slice(closeIdx + 2).trimStart();
			const firstSep = afterRaw[0];
			if (firstSep === '—' || firstSep === '–' || firstSep === '-' || firstSep === ':') {
				const desc = afterRaw.slice(1).trim();
				if (desc) {
					working = desc;
				}
			}
		}
	}

	let replaced = '';
	let rest = working;
	while (true) {
		const openIdx = rest.indexOf('{{');
		if (openIdx === -1) break;
		replaced += rest.slice(0, openIdx);
		const afterOpen = rest.slice(openIdx + 2);
		const closeIdx = afterOpen.indexOf('}}');
		if (closeIdx === -1) {
			replaced += rest.slice(openIdx);
			rest = '';
			break;
		}
		const readable = humanizePlaceholderKey(afterOpen.slice(0, closeIdx));
		if (readable) {
			replaced += readable;
		}
		rest = afterOpen.slice(closeIdx + 2);
	}
	replaced += rest;

	const collapsed = replaced.replace(/\s+/g, ' ').trim();
	const chars = Array.from(collapsed);
	if (chars.length === 0) return '';
	const first = chars[0];
	const upper = first.toLocaleUpperCase();
	if (first !== upper && first === first.toLocaleLowerCase()) {
		return `${upper}${chars.slice(1).join('')}`;
	}
	return collapsed;
}

function splitSectionAndBody(raw: string): { section: string | null; body: string } {
	const trimmed = raw.trim();
	const sepIdx = trimmed.indexOf(': ');
	if (sepIdx === -1) {
		return { section: null, body: trimmed };
	}
	const left = trimmed.slice(0, sepIdx).trim();
	const right = trimmed.slice(sepIdx + 2).trim();
	if (
		!left ||
		Array.from(left).length > 80 ||
		!right ||
		left.includes('{{') ||
		left.includes('}}') ||
		left.endsWith('.') ||
		left.endsWith('?') ||
		left.endsWith('!')
	) {
		return { section: null, body: trimmed };
	}

	const leftLower = left.toLowerCase();
	if (leftLower === 'bab wajib belum ada') {
		return { section: 'Bab Wajib Belum Ada', body: right };
	}

	const actionPrefixes = [
		'konfirmasi ',
		'mohon ',
		'tolong ',
		'belum ',
		'perlu ',
		'pastikan ',
		'lengkapi ',
		'kirim ',
		'unggah ',
		'upload ',
		'lampirkan ',
		'isi '
	];
	if (actionPrefixes.some((prefix) => leftLower.startsWith(prefix))) {
		return { section: null, body: trimmed };
	}

	return {
		section: left.replaceAll(' → ', ' — ').trim(),
		body: right
	};
}

export function formatGroupedMissingItems(items: string[]): { text: string; count: number } {
	const sections: { key: string; title: string; bodies: string[]; keys: Set<string> }[] = [];
	const sectionMap = new Map<string, { key: string; title: string; bodies: string[]; keys: Set<string> }>();
	const generalItems: string[] = [];
	const generalKeys = new Set<string>();

	for (const raw of items) {
		const { section, body: rawBody } = splitSectionAndBody(raw);
		const body = humanizeClientItemText(rawBody);
		if (!body) continue;
		const bodyKey = normalizeWaItemKey(body);
		if (!bodyKey) continue;

		if (section) {
			const secKey = section.toLowerCase();
			let bucket = sectionMap.get(secKey);
			if (!bucket) {
				bucket = { key: secKey, title: section, bodies: [], keys: new Set() };
				sectionMap.set(secKey, bucket);
				sections.push(bucket);
			}
			if (!bucket.keys.has(bodyKey)) {
				bucket.keys.add(bodyKey);
				bucket.bodies.push(body);
			}
		} else if (!generalKeys.has(bodyKey)) {
			generalKeys.add(bodyKey);
			generalItems.push(body);
		}
	}

	if (sections.length === 0) {
		const lines = generalItems.map((body, idx) => `${idx + 1}. ${body}`);
		return { text: lines.join('\n'), count: generalItems.length };
	}

	if (generalItems.length > 0) {
		sections.push({
			key: '__general__',
			title: 'Data Umum & Lampiran',
			bodies: generalItems,
			keys: generalKeys
		});
	}

	let num = 0;
	const blocks: string[] = [];
	for (const bucket of sections) {
		const blockLines = [`*${bucket.title}*`];
		for (const body of bucket.bodies) {
			num += 1;
			blockLines.push(`${num}. ${body}`);
		}
		blocks.push(blockLines.join('\n'));
	}

	return { text: blocks.join('\n\n'), count: num };
}

export function composePostDealFollowupWa(
	clientName: string,
	orderCode: string,
	reportLabel: string,
	unresolvedLabels: string[],
	sourceRevNum: number | null
): string {
	const { text: list, count } = formatGroupedMissingItems(unresolvedLabels);
	if (count === 0) return '';
	if (sourceRevNum !== null) {
		return `Halo kak ${clientName}! 👋\n\nUpdate revisi laporan ${reportLabel} (${orderCode}) — dari pengecekan versi sebelumnya (Rev #${sourceRevNum}), masih ada *${count} data* yang perlu dilengkapi supaya dokumennya bisa langsung kita finalisasi tanpa bagian kosong:\n\n${list}\n\nBoleh langsung dibalas di chat ini (bisa sebutkan nomornya atau kirim bertahap) beserta file tambahannya ya kak, biar langsung kita lengkapi! 🙏`;
	}
	return `Halo kak ${clientName}! 👋\n\nUpdate pengerjaan laporan ${reportLabel} (${orderCode}) — supaya penyusunan dokumennya lancar dan nggak ada bagian yang masih kosong, boleh bantu lengkapi *${count} data* berikut ya kak:\n\n${list}\n\nBoleh langsung dibalas di chat ini (bisa sebutkan nomornya atau kirim bertahap) beserta file tambahannya ya kak, biar langsung kita masukkan ke dokumen! 🙏`;
}

export const ORDER_FILE_LIMITS = {
	scanned_doc: 15,
	photo: 10,
	raw_docx: 3,
	guideline: 3
} as const;

export type DivisionId = 'workers' | 'qa' | 'scout' | 'designer' | 'researcher' | 'marketing';

export interface DivisionMeta {
	id: DivisionId;
	name: string;
	label: string;
	href: string;
	roleDesc: string;
	badgeBg: string;
	badgeText: string;
	badgeBorder: string;
}

export const DIVISION_META: Record<DivisionId, DivisionMeta> = {
	workers: {
		id: 'workers',
		name: 'Workers',
		label: 'Divisi Workers',
		href: '/orders',
		roleDesc: 'Data mentah klien, quote panduan, outline & produksi .docx',
		badgeBg: 'rgba(37, 99, 235, 0.12)',
		badgeText: '#2563EB',
		badgeBorder: 'rgba(37, 99, 235, 0.28)'
	},
	qa: {
		id: 'qa',
		name: 'QA',
		label: 'Divisi QA',
		href: '/qa',
		roleDesc: 'Audit dokumen .docx jadi, cek format & kelayakan kirim',
		badgeBg: 'rgba(13, 148, 136, 0.13)',
		badgeText: '#0D9488',
		badgeBorder: 'rgba(13, 148, 136, 0.30)'
	},
	scout: {
		id: 'scout',
		name: 'Scout',
		label: 'Divisi Scout',
		href: '/scout',
		roleDesc: 'Scrape & riset profil perusahaan/instansi atas request Workers',
		badgeBg: 'rgba(2, 132, 199, 0.12)',
		badgeText: '#0284C7',
		badgeBorder: 'rgba(2, 132, 199, 0.30)'
	},
	designer: {
		id: 'designer',
		name: 'Designer',
		label: 'Divisi Designer',
		href: '/',
		roleDesc: 'Studio carousel IG & publish via Unified Login',
		badgeBg: 'rgba(139, 92, 246, 0.12)',
		badgeText: '#7C3AED',
		badgeBorder: 'rgba(139, 92, 246, 0.28)'
	},
	researcher: {
		id: 'researcher',
		name: 'Researcher',
		label: 'Divisi Researcher',
		href: '/research',
		roleDesc: 'Riset tren konten & studi kasus anonim',
		badgeBg: 'rgba(5, 150, 105, 0.12)',
		badgeText: '#059669',
		badgeBorder: 'rgba(5, 150, 105, 0.28)'
	},
	marketing: {
		id: 'marketing',
		name: 'Marketing',
		label: 'Divisi Marketing',
		href: '/marketing',
		roleDesc: 'Ringkasan performa mingguan & Note Singkat LLM',
		badgeBg: 'rgba(217, 119, 6, 0.14)',
		badgeText: '#D97706',
		badgeBorder: 'rgba(217, 119, 6, 0.30)'
	}
};

export const SCOUT_STATUS_META: Record<
	string,
	{ label: string; bg: string; text: string; border: string }
> = {
	pending: {
		label: 'Menunggu',
		bg: 'rgba(254, 240, 138, 0.45)',
		text: '#854D0E',
		border: 'rgba(234, 179, 8, 0.45)'
	},
	in_progress: {
		label: 'Sedang Scrape',
		bg: 'rgba(2, 132, 199, 0.14)',
		text: '#0284C7',
		border: 'rgba(2, 132, 199, 0.35)'
	},
	completed: {
		label: 'Selesai',
		bg: 'rgba(16, 185, 129, 0.14)',
		text: '#059669',
		border: 'rgba(16, 185, 129, 0.35)'
	},
	failed: {
		label: 'Gagal',
		bg: 'var(--danger-soft)',
		text: 'var(--danger)',
		border: 'var(--danger-border)'
	}
};

export function inferCompanyNameFromNotes(text: string): string {
	const pattern =
		/\b((?:PT\.?|CV\.?|UD\.?|PD\.?|Perum|RSUD|RS|Dinas|Kantor|Bank|Koperasi|Yayasan|Balai|Puskesmas|Politeknik|Universitas|SMK|SMA|Kelurahan|Kecamatan|Desa|Bengkel|Klinik|Hotel)\s+[A-Za-z0-9][A-Za-z0-9\s&'/-]{2,65})/i;
	for (const line of text.split('\n')) {
		const m = line.match(pattern);
		if (m && m[1]) {
			let candidate = m[1].split(/[,.;(]/)[0].trim();
			candidate = candidate
				.replace(/\s+(?:selama|pada|dari|di|tanggal|dengan|yang)\b.*$/i, '')
				.replace(/:$/, '')
				.trim();
			if (candidate.length >= 5) return candidate.slice(0, 80);
		}
	}
	return '';
}

export function getDivisionForGate(gateType: string): DivisionId {
	if (gateType === 'order_qa') return 'qa';
	if (gateType === 'carousel_publish') return 'designer';
	if (gateType === 'research_idea') return 'researcher';
	if (gateType === 'marketing_weekly_report') return 'marketing';
	return 'workers';
}

export function isOrderInQaStage(order: {
	status: string;
	generated_docx_filename?: string | null;
}): boolean {
	return (
		order.status === 'qa_review' ||
		order.status === 'ready_to_send' ||
		order.status === 'completed_acc' ||
		(order.status === 'drafting' && Boolean(order.generated_docx_filename))
	);
}

export function isOrderRawProductionStage(order: {
	status: string;
	generated_docx_filename?: string | null;
}): boolean {
	return !isOrderInQaStage(order);
}

export interface OrderNotificationMeta {
	clientName: string;
	orderCode: string | null;
	deadlineAt: string | null;
	deadlineUrgency: 'overdue' | 'soon' | 'normal' | 'none';
	documentLabel: string;
	docxFilename: string | null;
	hasDocx: boolean;
	reportType: string | null;
	packageType: string | null;
}

export function extractOrderNotificationMeta(item: {
	entity_type: string;
	title: string;
	payload?: Record<string, unknown> | null;
}): OrderNotificationMeta | null {
	if (item.entity_type !== 'order') return null;
	const p = item.payload ?? {};
	const str = (key: string): string | null => {
		const v = p[key];
		return typeof v === 'string' && v.trim().length > 0 ? v.trim() : null;
	};

	const orderCode = str('order_code');
	let clientName = str('client_name');
	if (!clientName) {
		const parenMatch = item.title.match(/\(([^)]+)\)\s*$/);
		clientName = parenMatch ? parenMatch[1].trim() : orderCode ? `Klien ${orderCode}` : 'Klien';
	}

	const deadlineAt = str('deadline_at');
	let deadlineUrgency: OrderNotificationMeta['deadlineUrgency'] = 'none';
	if (deadlineAt) {
		const dt = new Date(deadlineAt);
		if (!Number.isNaN(dt.getTime())) {
			const diffMs = dt.getTime() - Date.now();
			if (diffMs < 0) deadlineUrgency = 'overdue';
			else if (diffMs <= 48 * 3600 * 1000) deadlineUrgency = 'soon';
			else deadlineUrgency = 'normal';
		}
	}

	const docxFilename = str('generated_docx_filename');
	const reportType = str('report_type');
	const packageType = str('package_type');

	let documentLabel = 'Dokumen Laporan';
	if (docxFilename) {
		documentLabel = docxFilename;
	} else if (reportType || packageType) {
		const reportText = reportType ? `Laporan ${reportType.toUpperCase()}` : 'Laporan';
		const pkgText =
			packageType === 'paket_lengkap'
				? 'Paket Lengkap'
				: packageType === 'paket_rapi'
					? 'Paket Rapi'
					: packageType;
		documentLabel = pkgText ? `${reportText} · ${pkgText}` : reportText;
	}

	return {
		clientName,
		orderCode,
		deadlineAt,
		deadlineUrgency,
		documentLabel,
		docxFilename,
		hasDocx: Boolean(docxFilename),
		reportType,
		packageType
	};
}
