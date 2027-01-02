<script lang="ts">
	import { page } from '$app/state';
	import { goto } from '$app/navigation';
	import { api } from '#lib/api.ts';
	import {
		composePostDealFollowupWa,
		copyToClipboard,
		formatBytes,
		formatGroupedMissingItems,
		formatIdr,
		formatRelativeTime,
		formatShortDate,
		GATE_TYPE_META,
		humanizeClientItemText,
		inferCompanyNameFromNotes,
		isWaLinkTooLong,
		ORDER_FILE_LIMITS,
		ORDER_STATUS_META,
		SCOUT_STATUS_META,
		toWaLink
	} from '#lib/format.ts';
	import DivisionIcon from '#lib/components/DivisionIcon.svelte';
	import { inbox } from '#lib/stores/inbox.svelte.ts';
	import { toast } from '#lib/stores/toast.svelte.ts';
	import type {
		CompanyScrapeRequest,
		FollowupMissingItem,
		OrderActivity,
		OrderDetail,
		OrderRevision,
		OrderStatus,
		QuoteBreakdownItem,
		QuoteEstimate
	} from '#lib/types.ts';
	import {
		ArrowLeft,
		BookOpen,
		Building2,
		CheckCircle2,
		ChevronDown,
		ChevronUp,
		Copy,
		Download,
		ExternalLink,
		FileCheck2,
		FileScan,
		FileText,
		GraduationCap,
		History,
		Image as ImageIcon,
		Inbox,
		Lock,
		MessageSquare,
		Pencil,
		Play,
		Plus,
		Radar,
		RefreshCw,
		RotateCcw,
		Save,
		ShieldAlert,
		ShieldCheck,
		SlidersHorizontal,
		Sparkles,
		Trash2,
		Upload,
		X,
		AlertTriangle
	} from 'lucide-svelte';

	const orderId = $derived(page.params.id ?? '');
	let order = $state<OrderDetail | null>(null);
	let loading = $state(true);
	let busyAction = $state<string | null>(null);
	let copiedWa = $state(false);
	let copiedFollowupWa = $state(false);
	let editingFollowupWa = $state(false);
	let customFollowupWaText = $state('');
	let showResolvedFollowup = $state(false);
	let followupOverrides = $state<Record<string, boolean>>({});
	let showDeleteConfirm = $state(false);

	// Divisi Scout Request Modal
	let showScoutModal = $state(false);
	let scoutCompanyName = $state('');
	let scoutCompanyUrl = $state('');
	let scoutLocationHint = $state('');
	let scoutNotes = $state('');
	let scoutPriority = $state<'normal' | 'urgent'>('normal');

	// Inline Client Info Editor (Name, WA, Major, Institution)
	let editingClientInfo = $state(false);
	let editClientName = $state('');
	let editClientWa = $state('');
	let editMajor = $state('');
	let editInstitutionName = $state('');

	// Per-Order Quote / Price Tweak Modal
	let showPriceModal = $state(false);
	let priceEstimatedPages = $state(15);
	let priceUrgencyLevel = $state<'reguler' | 'prioritas' | 'express'>('reguler');
	let priceRationale = $state('');
	let priceBreakdown = $state<QuoteBreakdownItem[]>([]);
	let priceDirectTotal = $state<number>(0);
	let priceSyncWaDraft = $state(true);

	const priceTotalIdr = $derived(
		Math.max(
			0,
			priceBreakdown.reduce((acc, item) => acc + (Math.round(Number(item.amount_idr) || 0)), 0)
		)
	);

	// Executive State Transition / Rollback Modal
	let showStateModal = $state(false);
	let targetStatus = $state<OrderStatus>('drafting');
	let stateReason = $state('');
	let archiveSnapshot = $state(true);

	// Executive Client File Manager (separated by domain)
	type ClientFileKind = 'photo' | 'scanned_doc' | 'raw_docx' | 'guideline';
	let showAddPhoto = $state(false);
	let addPhotoSelected = $state<File[]>([]);
	let showAddScan = $state(false);
	let addScanSelected = $state<File[]>([]);
	let showAddDocx = $state(false);
	let addDocxSelected = $state<File[]>([]);
	let showAddGuideline = $state(false);
	let addGuidelineSelected = $state<File[]>([]);
	let confirmDeleteFileId = $state<string | null>(null);
	let replacingFileId = $state<string | null>(null);
	let replacingFileKind = $state<string>('photo');
	let replaceInputEl = $state<HTMLInputElement | null>(null);

	// Editable WA Draft (Quote Awal)
	let editingWaDraft = $state(false);
	let editWaDraftText = $state('');

	// Editable Source of Truth (raw_notes & guideline_text)
	let editingSource = $state(false);
	let editRawNotes = $state('');
	let editGuidelineText = $state('');

	// Revision Log Expand State
	let expandedRevs = $state<Record<string, boolean>>({});

	const pipelineSteps: OrderStatus[] = [
		'intake_pending',
		'quoted',
		'outline_approval',
		'drafting',
		'qa_review',
		'ready_to_send',
		'completed_acc'
	];

	const activeIdx = $derived(order ? pipelineSteps.indexOf(order.status) : 0);
	const canBuildDocx = $derived(
		order !== null &&
			!['intake_pending', 'quoted', 'outline_approval'].includes(order.status) &&
			order.outline !== null
	);
	const photoFiles = $derived((order?.files ?? []).filter((f) => f.file_kind === 'photo'));
	const scannedDocFiles = $derived(
		(order?.files ?? []).filter((f) => f.file_kind === 'scanned_doc')
	);
	const rawDocxFiles = $derived((order?.files ?? []).filter((f) => f.file_kind === 'raw_docx'));
	const guidelineFiles = $derived((order?.files ?? []).filter((f) => f.file_kind === 'guideline'));
	const qaPreviewFiles = $derived((order?.files ?? []).filter((f) => f.file_kind === 'qa_preview'));
	const orderRevisions = $derived(order?.revisions ?? []);
	const orderScoutRequests = $derived(order?.scout_requests ?? []);
	const pendingPermissions = $derived(order?.pending_permissions ?? []);
	const orderActivities = $derived(order?.activities ?? []);

	function startEditClientInfo() {
		if (!order) return;
		editClientName = order.client_name;
		editClientWa = order.client_wa;
		editMajor = order.major ?? '';
		editInstitutionName = order.institution_name ?? '';
		editingClientInfo = true;
	}

	async function handleSaveClientInfo(e: SubmitEvent) {
		e.preventDefault();
		if (!order || busyAction !== null) return;
		if (!editClientName.trim() || !editClientWa.trim()) {
			toast.error('Nama klien dan nomor WA wajib diisi.');
			return;
		}
		const seq = loadSeq;
		busyAction = 'save-client-info';
		try {
			const updated = await api.updateOrder(order.id, {
				client_name: editClientName.trim(),
				client_wa: editClientWa.trim(),
				major: editMajor.trim(),
				institution_name: editInstitutionName.trim()
			});
			if (seq !== loadSeq) return;
			order = updated;
			editingClientInfo = false;
			toast.success('Info klien, jurusan & instansi diperbarui.');
		} catch (err) {
			toast.error(err instanceof Error ? err.message : 'Gagal memperbarui info klien');
		} finally {
			busyAction = null;
		}
	}

	function openPriceModal() {
		if (!order) return;
		const q = order.quote_estimate;
		priceEstimatedPages = q?.estimated_pages ?? 15;
		const rawUrg = (q?.urgency_level ?? 'reguler').toLowerCase();
		priceUrgencyLevel = rawUrg === 'express' || rawUrg === 'prioritas' ? rawUrg : 'reguler';
		priceRationale = q?.rationale ?? 'Penyesuaian harga oleh Admin';
		if (q && q.breakdown.length > 0) {
			priceBreakdown = q.breakdown.map((b) => ({ label: b.label, amount_idr: b.amount_idr }));
		} else {
			priceBreakdown = [
				{
					label: `${order.package_type === 'paket_lengkap' ? 'Paket Lengkap' : 'Paket Rapi'} — Laporan ${order.report_type.toUpperCase()}`,
					amount_idr: order.package_type === 'paket_lengkap' ? 120000 : 45000
				}
			];
		}
		priceDirectTotal = Math.max(
			0,
			priceBreakdown.reduce((acc, b) => acc + (Math.round(Number(b.amount_idr) || 0)), 0)
		);
		priceSyncWaDraft = order.status === 'intake_pending' || order.status === 'quoted';
		showPriceModal = true;
	}

	function addPriceRow(kind: 'item' | 'discount') {
		if (kind === 'discount') {
			priceBreakdown = [...priceBreakdown, { label: 'Diskon / Promo Admin', amount_idr: -10000 }];
		} else {
			priceBreakdown = [...priceBreakdown, { label: 'Biaya tambahan', amount_idr: 15000 }];
		}
	}

	function removePriceRow(idx: number) {
		priceBreakdown = priceBreakdown.filter((_, i) => i !== idx);
	}

	function applyDirectTotalOverride() {
		const target = Math.max(0, Math.round(Number(priceDirectTotal) || 0));
		const adjLabel = 'Penyesuaian / Diskon Admin';
		const withoutAdj = priceBreakdown.filter((b) => b.label.trim() !== adjLabel);
		const sumWithout = withoutAdj.reduce((acc, b) => acc + Math.round(Number(b.amount_idr) || 0), 0);
		const diff = target - sumWithout;
		if (diff === 0) {
			priceBreakdown = withoutAdj;
		} else {
			priceBreakdown = [...withoutAdj, { label: adjLabel, amount_idr: diff }];
		}
	}

	async function handleSavePriceTweak(e: SubmitEvent) {
		e.preventDefault();
		if (!order || busyAction !== null) return;
		const cleanedRows = priceBreakdown
			.map((r) => ({ label: r.label.trim(), amount_idr: Math.round(Number(r.amount_idr) || 0) }))
			.filter((r) => r.label.length > 0);
		if (cleanedRows.length === 0) {
			toast.error('Tambahkan minimal 1 baris rincian biaya.');
			return;
		}
		const total = Math.max(0, cleanedRows.reduce((acc, r) => acc + r.amount_idr, 0));
		const existing = order.quote_estimate;
		const urgMult =
			existing && existing.urgency_level === priceUrgencyLevel
				? existing.urgency_multiplier
				: priceUrgencyLevel === 'express'
					? 0.5
					: priceUrgencyLevel === 'prioritas'
						? 0.25
						: 0;
		const urgFee = cleanedRows
			.filter((r) => r.label.toLowerCase().includes('urgensi'))
			.reduce((acc, r) => acc + r.amount_idr, 0);
		const compFee = cleanedRows
			.filter((r) => r.label.toLowerCase().includes('kompleksitas'))
			.reduce((acc, r) => acc + r.amount_idr, 0);
		const nextQuote: QuoteEstimate = {
			base_price_idr: cleanedRows[0]?.amount_idr ?? total,
			estimated_pages: Math.max(1, Math.round(Number(priceEstimatedPages) || 1)),
			urgency_level: priceUrgencyLevel,
			urgency_multiplier: urgMult,
			urgency_fee_idr: urgFee,
			complexity_fee_idr: compFee,
			total_price_idr: total,
			breakdown: cleanedRows,
			rationale: priceRationale.trim() || 'Penyesuaian harga oleh Admin'
		};

		const seq = loadSeq;
		busyAction = 'save-price';
		try {
			const updated = await api.updateOrder(order.id, {
				quote_estimate: nextQuote,
				sync_wa_reply_draft: priceSyncWaDraft
			});
			if (seq !== loadSeq) return;
			order = updated;
			showPriceModal = false;
			toast.success(
				priceSyncWaDraft
					? `Harga diperbarui ke ${formatIdr(total)} & draft WA ikut disinkronkan!`
					: `Harga order diperbarui ke ${formatIdr(total)}.`
			);
			await inbox.refresh();
		} catch (err) {
			toast.error(err instanceof Error ? err.message : 'Gagal memperbarui harga order');
		} finally {
			busyAction = null;
		}
	}

	function openScoutModal() {
		if (!order) return;
		const combined = `${order.raw_notes}\n${order.raw_docx_extracted_text}`;
		scoutCompanyName = inferCompanyNameFromNotes(combined) || order.institution_name || '';
		scoutCompanyUrl = '';
		scoutLocationHint = '';
		scoutNotes = '';
		scoutPriority = 'normal';
		showScoutModal = true;
	}

	async function submitOrderScout(runNow: boolean) {
		if (!order || busyAction !== null) return;
		if (!scoutCompanyName.trim()) {
			toast.error('Masukkan nama perusahaan / instansi yang ingin dicari Scout.');
			return;
		}
		const seq = loadSeq;
		busyAction = runNow ? 'scout-create-run' : 'scout-create';
		try {
			const created = await api.requestOrderCompanyScout(order.id, {
				company_name: scoutCompanyName.trim(),
				company_url: scoutCompanyUrl.trim() || null,
				location_hint: scoutLocationHint.trim() || null,
				focus_fields: ['Alamat', 'Profil / Sejarah', 'Visi & Misi', 'Kontak Resmi'],
				request_notes: scoutNotes.trim() || undefined,
				priority: scoutPriority,
				run_immediately: runNow
			});
			if (seq !== loadSeq) return;
			showScoutModal = false;
			if (created.status === 'completed') {
				toast.success(`Scout selesai mencari "${created.company_name}"! Klik Terapkan ke Catatan.`);
			} else if (created.status === 'failed') {
				toast.error(`Request masuk, namun scrape gagal: ${created.last_error ?? 'cek URL'}`);
			} else {
				toast.success(`Request "${created.company_name}" dikirim ke antrean Divisi Scout!`);
			}
			await loadOrder(order.id);
		} catch (err) {
			toast.error(err instanceof Error ? err.message : 'Gagal mengirim request ke Divisi Scout');
		} finally {
			busyAction = null;
		}
	}

	async function handleRunOrderScout(req: CompanyScrapeRequest) {
		if (!order || busyAction !== null) return;
		const seq = loadSeq;
		busyAction = `scout-run-${req.id}`;
		try {
			const updated = await api.runScoutRequest(req.id);
			if (seq !== loadSeq) return;
			if (updated.status === 'completed') {
				toast.success(`Scrape selesai untuk "${updated.company_name}"!`);
			} else {
				toast.error(`Scrape gagal: ${updated.last_error ?? 'sumber tidak dapat diakses'}`);
			}
			await loadOrder(order.id);
		} catch (err) {
			toast.error(err instanceof Error ? err.message : 'Gagal menjalankan scrape Scout');
		} finally {
			busyAction = null;
		}
	}

	async function handleApplyOrderScout(req: CompanyScrapeRequest) {
		if (!order || busyAction !== null) return;
		const seq = loadSeq;
		busyAction = `scout-apply-${req.id}`;
		try {
			const res = await api.applyScoutToOrder(req.id);
			if (seq !== loadSeq) return;
			order = res.order;
			resetFollowupOverrides();
			toast.success(`Data "${req.company_name}" diterapkan ke Source of Truth order!`);
			await inbox.refresh();
		} catch (err) {
			toast.error(err instanceof Error ? err.message : 'Gagal menerapkan data Scout ke order');
		} finally {
			busyAction = null;
		}
	}
	const hasGeneratedArtifacts = $derived(
		order !== null && (Boolean(order.generated_docx_filename) || order.qa_report !== null)
	);
	const isModalRollback = $derived(
		order !== null && pipelineSteps.indexOf(targetStatus) < pipelineSteps.indexOf(order.status)
	);

	function normKey(s: string): string {
		return s
			.toLowerCase()
			.replace(/[^a-z0-9\s]/g, '')
			.replace(/\s+/g, ' ')
			.trim();
	}

	function coreText(s: string): string {
		const idx = s.lastIndexOf(': ');
		return (idx >= 0 ? s.slice(idx + 2) : s).trim();
	}

	function mergeUniqueItems(primary: string[], extra: string[]): string[] {
		const out: string[] = [];
		const keys: string[] = [];
		for (const raw of [...primary, ...extra]) {
			const trimmed = raw.trim();
			if (!trimmed) continue;
			const key = normKey(trimmed);
			const cKey = normKey(coreText(trimmed));
			if (!key) continue;
			const dup = keys.some(
				(e) =>
					e === key ||
					(cKey.length >= 12 && e.includes(cKey)) ||
					(e.length >= 12 && key.includes(e))
			);
			if (!dup) {
				keys.push(key);
				out.push(trimmed);
			}
		}
		return out;
	}

	const falseCompleteRegex =
		/(?:udah|sudah)\s+lengkap|bahan utama lengkap|semua bahan lengkap|semua data lengkap|tidak ada bahan yang kurang|nggak ada yang kurang/i;
	const conditionalCompleteRegex =
		/\b(?:kalau|jika|bila|apabila|agar|supaya|biar|setelah|begitu|sebelum)\b[^.!?\n]*(?:(?:udah|sudah)\s+lengkap|bahan utama lengkap|semua bahan lengkap|semua data lengkap)/i;

	function lineHasFalseCompleteClaim(line: string): boolean {
		if (!falseCompleteRegex.test(line)) return false;
		const clauses = line.split(/(?<=[.!?])\s+/);
		return clauses.some(
			(clause) => falseCompleteRegex.test(clause) && !conditionalCompleteRegex.test(clause)
		);
	}

	function textHasFalseCompleteClaim(text: string): boolean {
		return text.split('\n').some(lineHasFalseCompleteClaim);
	}

	const outlineConfirmationItems = $derived.by(() => {
		const chapters = order?.outline ?? [];
		const raw: string[] = [];
		for (const ch of chapters) {
			for (const sub of ch.subsections ?? []) {
				const prefix = (sub.title?.trim() || ch.title?.trim() || '').trim();
				for (const item of sub.needs_confirmation_items ?? []) {
					const cleaned = item.trim();
					if (!cleaned) continue;
					if (prefix && !cleaned.toLowerCase().includes(prefix.toLowerCase())) {
						raw.push(`${prefix}: ${cleaned}`);
					} else {
						raw.push(cleaned);
					}
				}
			}
		}
		return mergeUniqueItems(raw, []);
	});

	const allPendingClientItems = $derived(
		mergeUniqueItems(order?.extracted_guideline?.missing_materials ?? [], outlineConfirmationItems)
	);

	const waDraftHasFalseComplete = $derived(
		allPendingClientItems.length > 0 &&
			Boolean(order?.wa_reply_draft) &&
			textHasFalseCompleteClaim(order!.wa_reply_draft!)
	);

	const waDraftAlreadyHasOutlineSyncOrTruncation = $derived.by(() => {
		const draft = order?.wa_reply_draft ?? '';
		if (!draft) return false;
		return (
			draft.includes('Tambahan data yang masih perlu dikonfirmasi (dari Outline):') ||
			/poin(?:\s+konfirmasi)?\s+lainnya/i.test(draft)
		);
	});

	const uncoveredOutlineItems = $derived.by(() => {
		const draft = order?.wa_reply_draft ?? '';
		if (!draft || outlineConfirmationItems.length === 0 || waDraftAlreadyHasOutlineSyncOrTruncation) {
			return [];
		}
		const draftNorm = normKey(draft);
		return outlineConfirmationItems.filter((item) => {
			const rawCore = coreText(item);
			const cKey = normKey(rawCore);
			const humanKey = normKey(humanizeClientItemText(rawCore));
			const hasRaw = cKey.length >= 10 ? draftNorm.includes(cKey) : draftNorm.includes(normKey(item));
			const hasHuman = humanKey.length >= 10 && draftNorm.includes(humanKey);
			return !hasRaw && !hasHuman;
		});
	});

	const waDraftMissingOutlineItems = $derived(
		!waDraftHasFalseComplete && uncoveredOutlineItems.length > 0
	);

	function formatWaBullets(items: string[]): string {
		return formatGroupedMissingItems(items).text;
	}

	const effectiveWaReplyDraft = $derived.by(() => {
		const raw = order?.wa_reply_draft ?? '';
		if (!raw) return '';
		if (waDraftHasFalseComplete) {
			const kept = raw
				.split('\n')
				.filter((line) => !lineHasFalseCompleteClaim(line))
				.join('\n')
				.trim();
			const block = `Biar hasilnya makin presisi & nggak ada bagian yang masih kosong, boleh bantu kirim/konfirmasi data berikut ya:\n\n${formatWaBullets(allPendingClientItems)}`;
			if (!kept) return block;
			const gasIdx = kept.indexOf('Kalau udah cocok');
			if (gasIdx > 0) {
				return `${kept.slice(0, gasIdx).trim()}\n\n${block}\n\n${kept.slice(gasIdx).trim()}`;
			}
			return `${kept}\n\n${block}`;
		}
		if (waDraftMissingOutlineItems) {
			return `${raw.trim()}\n\nTambahan data yang masih perlu dikonfirmasi (dari Outline):\n\n${formatWaBullets(uncoveredOutlineItems)}`;
		}
		return raw;
	});

	const reportTypeLabelMap: Record<string, string> = {
		pkl: 'PKL',
		kkn: 'KKN',
		lpj: 'LPJ',
		lainnya: 'Lainnya'
	};

	const followupSummary = $derived(order?.followup_missing ?? null);
	const followupItems = $derived(followupSummary?.items ?? []);

	function isItemIncludedInFollowup(item: FollowupMissingItem): boolean {
		return item.id in followupOverrides ? followupOverrides[item.id] : !item.resolved;
	}

	const activeFollowupItems = $derived(
		followupItems.filter((item) => isItemIncludedInFollowup(item))
	);
	const autoResolvedItems = $derived(followupItems.filter((item) => item.resolved));
	const pendingFollowupItems = $derived(followupItems.filter((item) => !item.resolved));
	const hasManualFollowupOverrides = $derived(Object.keys(followupOverrides).length > 0);

	function composeClientFollowupWa(
		clientName: string,
		orderCode: string,
		reportType: string,
		unresolvedLabels: string[],
		sourceRevNum: number | null
	): string {
		const cleaned = mergeUniqueItems(unresolvedLabels, []);
		if (cleaned.length === 0) return '';
		const reportLabel = reportTypeLabelMap[reportType] ?? reportType.toUpperCase();
		return composePostDealFollowupWa(clientName, orderCode, reportLabel, cleaned, sourceRevNum);
	}

	const generatedFollowupWaText = $derived.by(() => {
		if (!order || activeFollowupItems.length === 0) return '';
		if (!hasManualFollowupOverrides && followupSummary?.wa_followup_text) {
			return followupSummary.wa_followup_text;
		}
		const useRevContext =
			followupSummary?.source_mode === 'revision_log' || followupSummary?.source_mode === 'mixed';
		const revNum = useRevContext ? (followupSummary?.source_revision_number ?? null) : null;
		return composeClientFollowupWa(
			order.client_name,
			order.order_code,
			order.report_type,
			activeFollowupItems.map((i) => i.label),
			revNum
		);
	});

	const effectiveFollowupWaText = $derived(
		editingFollowupWa ? customFollowupWaText : generatedFollowupWaText
	);

	function resetFollowupOverrides() {
		followupOverrides = {};
		editingFollowupWa = false;
		customFollowupWaText = '';
	}

	function toggleFollowupItem(item: FollowupMissingItem) {
		const currentlyIncluded = isItemIncludedInFollowup(item);
		const nextIncluded = !currentlyIncluded;
		const defaultIncluded = !item.resolved;
		if (nextIncluded === defaultIncluded) {
			const next = { ...followupOverrides };
			delete next[item.id];
			followupOverrides = next;
		} else {
			followupOverrides = {
				...followupOverrides,
				[item.id]: nextIncluded
			};
		}
		editingFollowupWa = false;
	}

	function startEditFollowupWa() {
		customFollowupWaText = generatedFollowupWaText;
		editingFollowupWa = true;
	}

	function jumpToSourceOfTruth() {
		startEditSource();
		const el = document.getElementById('source-of-truth');
		if (el) {
			el.scrollIntoView({ behavior: 'smooth', block: 'start' });
		}
	}

	const draftMarkerRegex = /(\[PERLU KONFIRMASI KLIEN[^\]]*\])/gi;

	function splitMarkers(text: string): { text: string; highlight: boolean }[] {
		const parts = text.split(draftMarkerRegex);
		return parts
			.filter((p) => p.length > 0)
			.map((p) => ({
				text: p,
				highlight: p.toUpperCase().startsWith('[PERLU KONFIRMASI KLIEN')
			}));
	}

	function acceptForKind(kind: string): string {
		if (kind === 'raw_docx') return '.docx,.txt,.md';
		if (kind === 'photo')
			return 'image/png,image/jpeg,image/webp,image/gif,image/bmp,image/avif,.png,.jpg,.jpeg,.webp,.jfif,.gif,.bmp,.avif';
		if (kind === 'scanned_doc')
			return '.pdf,application/pdf,image/png,image/jpeg,image/webp,image/gif,image/bmp,image/avif,.png,.jpg,.jpeg,.webp,.jfif,.gif,.bmp,.avif';
		return '.pdf,.docx,.txt,.md,image/png,image/jpeg,image/webp,.png,.jpg,.jpeg,.webp,.jfif';
	}

	function fileKindLabel(kind: string): string {
		if (kind === 'raw_docx') return 'Dokumen Mentah';
		if (kind === 'guideline') return 'Panduan Format';
		if (kind === 'scanned_doc') return 'Scan Dokumen';
		if (kind === 'photo') return 'Foto Dokumentasi';
		return kind;
	}

	function revisionTriggerLabel(trigger: string): string {
		if (trigger === 'qa_completed') return 'Audit QA Selesai';
		if (trigger === 'worker_qa_submitted') return 'QA Worker Masuk';
		if (trigger === 'docx_replaced') return 'Sebelum Ganti .docx';
		if (trigger === 'source_updated') return 'Sebelum Ubah Catatan';
		if (trigger === 'status_reverted') return 'Sebelum Mundur State';
		if (trigger === 'status_changed') return 'Perubahan State';
		return trigger;
	}

	function activityActionLabel(action: string): string {
		if (action === 'created') return 'Order dibuat';
		if (action === 'updated') return 'Data order diperbarui';
		if (action === 'status_changed') return 'Status order berubah';
		if (action === 'status_reverted') return 'State dikembalikan (revisi)';
		if (action === 'files_added') return 'File klien ditambahkan';
		if (action === 'client_file_replaced') return 'File klien diganti';
		if (action === 'client_file_deleted') return 'File klien dihapus';
		if (action === 'docx_built') return 'File .docx dirakit';
		if (action === 'worker_docx_uploaded') return 'Worker mengunggah .docx';
		if (action === 'worker_qa_previews_uploaded') return 'Preview halaman QA diunggah';
		if (action === 'worker_stage_submitted') return 'Worker mengirim laporan tahap';
		if (action === 'qa_reviewed') return 'Audit QA selesai';
		if (action === 'quote_approved') return 'Quote & panduan di-ACC';
		if (action === 'quote_rejected') return 'Quote diminta revisi';
		if (action === 'outline_approved') return 'Outline di-ACC';
		if (action === 'outline_rejected') return 'Outline diminta revisi';
		if (action === 'qa_approved') return 'Hasil QA di-ACC';
		if (action === 'qa_rejected') return 'Hasil QA diminta revisi';
		if (action === 'flywheel_sent') return 'Dikirim ke Researcher (anonim)';
		if (action === 'scout_requested') return 'Request Divisi Scout dibuat';
		if (action === 'scout_data_applied') return 'Data Divisi Scout diterapkan';
		if (action === 'quote_updated') return 'Harga quote diubah';
		return action;
	}

	function activityDetailText(act: OrderActivity): string {
		const d = act.details ?? {};
		const parts: string[] = [];
		if (typeof d.from === 'string' && typeof d.to === 'string') {
			const fromLabel = ORDER_STATUS_META[d.from]?.shortLabel ?? d.from;
			const toLabel = ORDER_STATUS_META[d.to]?.shortLabel ?? d.to;
			parts.push(`${fromLabel} → ${toLabel}`);
		}
		if (typeof d.old_total_idr === 'number' && typeof d.new_total_idr === 'number') {
			parts.push(`${formatIdr(d.old_total_idr)} → ${formatIdr(d.new_total_idr)}`);
		} else if (typeof d.new_total_idr === 'number') {
			parts.push(`Total: ${formatIdr(d.new_total_idr)}`);
		}
		if (typeof d.old_filename === 'string' && typeof d.new_filename === 'string') {
			parts.push(`${d.old_filename} → ${d.new_filename}`);
		} else if (typeof d.filename === 'string') {
			parts.push(d.filename);
		}
		if (typeof d.company_name === 'string' && d.company_name.trim()) {
			parts.push(d.company_name.trim());
		}
		if (typeof d.added_count === 'number') {
			parts.push(`+${d.added_count} file`);
		}
		if (typeof d.archived_revision === 'number') {
			parts.push(`Arsip Rev #${d.archived_revision}`);
		}
		if (typeof d.reason === 'string' && d.reason.trim()) {
			parts.push(`"${d.reason.trim()}"`);
		}
		return parts.join(' · ');
	}

	function openStateModal(preselect?: OrderStatus) {
		if (!order) return;
		if (preselect && preselect !== order.status) {
			targetStatus = preselect;
		} else {
			const fallbackIdx = Math.max(0, pipelineSteps.indexOf(order.status) - 1);
			targetStatus = pipelineSteps[fallbackIdx] === order.status ? 'drafting' : pipelineSteps[fallbackIdx];
		}
		stateReason = '';
		archiveSnapshot = true;
		showStateModal = true;
	}

	function toggleRevisionExpand(revId: string) {
		expandedRevs = {
			...expandedRevs,
			[revId]: !expandedRevs[revId]
		};
	}

	function startEditSource() {
		if (!order) return;
		editRawNotes = order.raw_notes;
		editGuidelineText = order.guideline_text;
		editingSource = true;
	}

	function remainingSlotsForKind(kind: ClientFileKind): number {
		const existingCount =
			kind === 'photo'
				? photoFiles.length
				: kind === 'scanned_doc'
					? scannedDocFiles.length
					: kind === 'raw_docx'
						? rawDocxFiles.length
						: guidelineFiles.length;
		return Math.max(0, ORDER_FILE_LIMITS[kind] - existingCount);
	}

	function appendSelectedFiles(
		current: File[],
		incomingList: FileList | null,
		maxTotal: number,
		label: string,
		kindLimit: number
	): File[] {
		const incoming = incomingList ? Array.from(incomingList) : [];
		if (incoming.length === 0) return current;
		const seen = new Set(current.map((f) => `${f.name}:${f.size}:${f.lastModified}`));
		const next = [...current];
		let dropped = 0;
		for (const file of incoming) {
			const key = `${file.name}:${file.size}:${file.lastModified}`;
			if (seen.has(key)) continue;
			if (next.length >= maxTotal) {
				dropped += 1;
				continue;
			}
			seen.add(key);
			next.push(file);
		}
		if (dropped > 0) {
			toast.error(
				`Maksimal ${kindLimit} file ${label} per order (sisa slot: ${maxTotal}, ${dropped} file dilewati).`
			);
		}
		return next;
	}

	function handleDomainFilePick(kind: ClientFileKind, e: Event) {
		const input = e.currentTarget as HTMLInputElement;
		const maxSlots = remainingSlotsForKind(kind);
		const label = fileKindLabel(kind);
		const kindLimit = ORDER_FILE_LIMITS[kind];
		if (kind === 'photo') {
			addPhotoSelected = appendSelectedFiles(
				addPhotoSelected,
				input.files,
				maxSlots,
				label,
				kindLimit
			);
		} else if (kind === 'scanned_doc') {
			addScanSelected = appendSelectedFiles(
				addScanSelected,
				input.files,
				maxSlots,
				label,
				kindLimit
			);
		} else if (kind === 'raw_docx') {
			addDocxSelected = appendSelectedFiles(
				addDocxSelected,
				input.files,
				maxSlots,
				label,
				kindLimit
			);
		} else {
			addGuidelineSelected = appendSelectedFiles(
				addGuidelineSelected,
				input.files,
				maxSlots,
				label,
				kindLimit
			);
		}
		input.value = '';
	}

	function removeDomainSelected(kind: ClientFileKind, idx: number) {
		if (kind === 'photo') {
			addPhotoSelected = addPhotoSelected.filter((_, i) => i !== idx);
		} else if (kind === 'scanned_doc') {
			addScanSelected = addScanSelected.filter((_, i) => i !== idx);
		} else if (kind === 'raw_docx') {
			addDocxSelected = addDocxSelected.filter((_, i) => i !== idx);
		} else {
			addGuidelineSelected = addGuidelineSelected.filter((_, i) => i !== idx);
		}
	}

	function triggerReplaceFile(fileId: string, fileKind: string) {
		if (busyAction !== null) return;
		confirmDeleteFileId = null;
		replacingFileId = fileId;
		replacingFileKind = fileKind;
		if (replaceInputEl) {
			replaceInputEl.value = '';
			replaceInputEl.accept = acceptForKind(fileKind);
			replaceInputEl.click();
		}
	}

	async function handleReplaceFileChange(e: Event) {
		const input = e.currentTarget as HTMLInputElement;
		const file = input.files?.[0];
		if (!file || !order || !replacingFileId) {
			replacingFileId = null;
			input.value = '';
			return;
		}
		const targetFileId = replacingFileId;
		const targetKind = replacingFileKind;
		const seq = loadSeq;
		busyAction = `replace-${targetFileId}`;
		try {
			const updated = await api.replaceOrderFile(order.id, targetFileId, file, targetKind);
			if (seq !== loadSeq) return;
			order = updated;
			resetFollowupOverrides();
			if (targetKind === 'guideline') {
				editingSource = false;
			}
			toast.success(`File diganti dengan "${file.name}"`);
			await inbox.refresh();
		} catch (err) {
			toast.error(err instanceof Error ? err.message : 'Gagal mengganti file klien');
		} finally {
			busyAction = null;
			replacingFileId = null;
			input.value = '';
		}
	}

	async function handleAddDomainFiles(kind: ClientFileKind) {
		if (!order || busyAction !== null) return;
		const selected =
			kind === 'photo'
				? addPhotoSelected
				: kind === 'scanned_doc'
					? addScanSelected
					: kind === 'raw_docx'
						? addDocxSelected
						: addGuidelineSelected;
		if (selected.length === 0) {
			toast.error(`Pilih minimal satu ${fileKindLabel(kind).toLowerCase()} untuk diunggah.`);
			return;
		}
		const seq = loadSeq;
		busyAction = `add-${kind}`;
		try {
			const fd = new FormData();
			for (const f of selected) {
				fd.append(kind, f);
			}
			const updated = await api.addOrderFiles(order.id, fd);
			if (seq !== loadSeq) return;
			order = updated;
			resetFollowupOverrides();
			toast.success(`${selected.length} ${fileKindLabel(kind).toLowerCase()} ditambahkan.`);
			if (kind === 'photo') {
				addPhotoSelected = [];
				showAddPhoto = false;
			} else if (kind === 'scanned_doc') {
				addScanSelected = [];
				showAddScan = false;
			} else if (kind === 'raw_docx') {
				addDocxSelected = [];
				showAddDocx = false;
			} else {
				addGuidelineSelected = [];
				showAddGuideline = false;
				editingSource = false;
			}
			await inbox.refresh();
		} catch (err) {
			toast.error(
				err instanceof Error ? err.message : `Gagal menambahkan ${fileKindLabel(kind).toLowerCase()}`
			);
		} finally {
			busyAction = null;
		}
	}

	function startEditWaDraft() {
		editWaDraftText = effectiveWaReplyDraft;
		editingWaDraft = true;
	}

	async function handleSaveWaDraft(nextText: string) {
		if (!order) return;
		const seq = loadSeq;
		busyAction = 'save-wa';
		try {
			const updated = await api.updateOrder(order.id, { wa_reply_draft: nextText });
			if (seq !== loadSeq) return;
			order = updated;
			editingWaDraft = false;
			toast.success('Draft balasan WA disimpan & disinkronkan.');
		} catch (err) {
			toast.error(err instanceof Error ? err.message : 'Gagal menyimpan draft WA');
		} finally {
			busyAction = null;
		}
	}

	async function handleDeleteClientFile(fileId: string, filename: string) {
		if (!order || busyAction !== null) return;
		const seq = loadSeq;
		busyAction = `del-file-${fileId}`;
		try {
			const updated = await api.deleteOrderFile(order.id, fileId);
			if (seq !== loadSeq) return;
			order = updated;
			resetFollowupOverrides();
			toast.success(`File "${filename}" dihapus`);
			confirmDeleteFileId = null;
			await inbox.refresh();
		} catch (err) {
			toast.error(err instanceof Error ? err.message : 'Gagal menghapus file klien');
		} finally {
			busyAction = null;
		}
	}

	async function handleSaveSource() {
		if (!order) return;
		const seq = loadSeq;
		busyAction = 'save-source';
		try {
			const updated = await api.updateOrder(order.id, {
				raw_notes: editRawNotes,
				guideline_text: editGuidelineText
			});
			if (seq !== loadSeq) return;
			order = updated;
			resetFollowupOverrides();
			editingSource = false;
			toast.success('Source of Truth catatan mentah & panduan diperbarui!');
			await inbox.refresh();
		} catch (err) {
			toast.error(err instanceof Error ? err.message : 'Gagal menyimpan catatan mentah');
		} finally {
			busyAction = null;
		}
	}

	async function handleTransitionState(e: SubmitEvent) {
		e.preventDefault();
		if (!order) return;
		if (targetStatus === order.status) {
			toast.error('Pilih state tujuan yang berbeda dari state saat ini.');
			return;
		}
		const seq = loadSeq;
		busyAction = 'transition-state';
		try {
			const prevLabel = ORDER_STATUS_META[order.status]?.shortLabel ?? order.status;
			const nextLabel = ORDER_STATUS_META[targetStatus]?.shortLabel ?? targetStatus;
			const updated = await api.transitionOrderState(order.id, {
				target_status: targetStatus,
				reason: stateReason.trim() || undefined,
				archive_snapshot: archiveSnapshot
			});
			if (seq !== loadSeq) return;
			order = updated;
			resetFollowupOverrides();
			showStateModal = false;
			toast.success(`State order berubah: ${prevLabel} → ${nextLabel}`);
			await inbox.refresh();
		} catch (err) {
			toast.error(err instanceof Error ? err.message : 'Gagal mengubah state order');
		} finally {
			busyAction = null;
		}
	}

	let loadSeq = 0;
	let lastOrderId = '';

	function resetTransientOrderState() {
		busyAction = null;
		copiedWa = false;
		copiedFollowupWa = false;
		showResolvedFollowup = false;
		resetFollowupOverrides();
		showDeleteConfirm = false;
		showScoutModal = false;
		showPriceModal = false;
		editingClientInfo = false;
		showStateModal = false;
		stateReason = '';
		archiveSnapshot = true;
		showAddPhoto = false;
		addPhotoSelected = [];
		showAddScan = false;
		addScanSelected = [];
		showAddDocx = false;
		addDocxSelected = [];
		showAddGuideline = false;
		addGuidelineSelected = [];
		confirmDeleteFileId = null;
		replacingFileId = null;
		editingWaDraft = false;
		editWaDraftText = '';
		editingSource = false;
		editRawNotes = '';
		editGuidelineText = '';
		expandedRevs = {};
	}

	async function loadOrder(targetId = orderId) {
		if (!targetId) return;
		const seq = ++loadSeq;
		loading = true;
		try {
			const fetched = await api.getOrder(targetId);
			if (seq !== loadSeq) return;
			order = fetched;
		} catch (err) {
			if (seq !== loadSeq) return;
			order = null;
			toast.error(err instanceof Error ? err.message : 'Gagal memuat detail order');
		} finally {
			if (seq === loadSeq) {
				loading = false;
			}
		}
	}

	async function runAction(actionKey: string, fn: () => Promise<OrderDetail>, successMsg: string) {
		const seq = loadSeq;
		busyAction = actionKey;
		try {
			const updated = await fn();
			if (seq !== loadSeq) return;
			order = updated;
			resetFollowupOverrides();
			if (['extract', 'quote', 'outline', 'qa'].includes(actionKey)) {
				editingWaDraft = false;
			}
			toast.success(successMsg);
			await inbox.refresh();
		} catch (err) {
			toast.error(err instanceof Error ? err.message : 'Proses gagal dijalankan');
		} finally {
			if (seq === loadSeq) {
				busyAction = null;
			}
		}
	}

	async function handleCopyWa() {
		const text = editingWaDraft ? editWaDraftText : effectiveWaReplyDraft;
		if (!text) return;
		if (await copyToClipboard(text)) {
			copiedWa = true;
			toast.success('Draft balasan WA awal disalin');
			setTimeout(() => (copiedWa = false), 1600);
		}
	}

	async function handleCopyFollowupWa() {
		if (!effectiveFollowupWaText) return;
		if (await copyToClipboard(effectiveFollowupWaText)) {
			copiedFollowupWa = true;
			toast.success('Pesan WA Follow-Up data kurang disalin!');
			setTimeout(() => (copiedFollowupWa = false), 1600);
		}
	}

	function handleOpenWaClick(message: string) {
		if (!message || !isWaLinkTooLong(message)) return;
		void copyToClipboard(message).then((ok) => {
			if (ok) {
				toast.success(
					'Pesan lengkap disalin ke clipboard — tinggal tempel (Ctrl+V) di WhatsApp agar tidak terpotong!'
				);
			}
		});
	}

	async function handleDownloadDocx() {
		if (!order) return;
		busyAction = 'download';
		try {
			const { blob, filename } = await api.downloadOrderDocxBlob(order.id);
			const url = URL.createObjectURL(blob);
			const a = document.createElement('a');
			a.href = url;
			a.download = filename;
			document.body.appendChild(a);
			a.click();
			document.body.removeChild(a);
			URL.revokeObjectURL(url);
			toast.success(`Mengunduh ${filename}`);
		} catch (err) {
			toast.error(err instanceof Error ? err.message : 'Gagal mengunduh .docx');
		} finally {
			busyAction = null;
		}
	}

	async function handleDownloadRevisionDocx(rev: OrderRevision) {
		if (!order) return;
		busyAction = `dl-rev-${rev.id}`;
		try {
			const { blob, filename } = await api.downloadOrderRevisionDocxBlob(order.id, rev.id);
			const url = URL.createObjectURL(blob);
			const a = document.createElement('a');
			a.href = url;
			a.download = filename;
			document.body.appendChild(a);
			a.click();
			document.body.removeChild(a);
			URL.revokeObjectURL(url);
			toast.success(`Mengunduh arsip ${filename}`);
		} catch (err) {
			toast.error(err instanceof Error ? err.message : 'Gagal mengunduh .docx revisi');
		} finally {
			busyAction = null;
		}
	}

	async function handleFlywheel() {
		if (!order) return;
		const seq = loadSeq;
		busyAction = 'flywheel';
		try {
			const idea = await api.triggerOrderFlywheel(order.id);
			if (seq !== loadSeq) return;
			toast.success(`Studi kasus anonim "${idea.title}" masuk ke Research & Ide!`);
			await Promise.all([loadOrder(order.id), inbox.refresh()]);
		} catch (err) {
			toast.error(err instanceof Error ? err.message : 'Gagal mengirim ke Tim Riset');
		} finally {
			if (seq === loadSeq) {
				busyAction = null;
			}
		}
	}

	async function handleDelete() {
		if (!order) return;
		busyAction = 'delete';
		try {
			await api.deleteOrder(order.id);
			toast.success(`Order ${order.order_code} dihapus`);
			await inbox.refresh();
			goto('/orders');
		} catch (err) {
			toast.error(err instanceof Error ? err.message : 'Gagal menghapus order');
		} finally {
			busyAction = null;
		}
	}

	async function quickDecide(permId: string, decision: 'approve' | 'reject') {
		const seq = loadSeq;
		const currentId = orderId;
		busyAction = `perm-${permId}`;
		try {
			await api.decidePermission(permId, decision);
			if (seq !== loadSeq) return;
			toast.success(decision === 'approve' ? 'Gerbang di-Approve!' : 'Gerbang ditolak / diminta revisi');
			await Promise.all([loadOrder(currentId), inbox.refresh()]);
			if (seq === loadSeq) {
				resetFollowupOverrides();
			}
		} catch (err) {
			toast.error(err instanceof Error ? err.message : 'Gagal memproses keputusan');
		} finally {
			if (seq === loadSeq) {
				busyAction = null;
			}
		}
	}

	$effect(() => {
		const nextId = orderId;
		if (!nextId || nextId === lastOrderId) return;
		lastOrderId = nextId;
		resetTransientOrderState();
		void loadOrder(nextId);
	});
</script>

<svelte:head>
	<title>{order ? `${order.order_code} — Workers` : 'Detail Order'} — diformat.id</title>
</svelte:head>

<div class="space-y-6">
	<!-- Breadcrumb + Header -->
	<div class="flex flex-wrap items-center justify-between gap-3">
		<a href="/orders" class="btn-ghost text-xs py-1.5 px-3">
			<ArrowLeft class="h-3.5 w-3.5" />
			Kembali ke Tim Workers
		</a>
		{#if order}
			<div class="flex flex-wrap items-center gap-2">
				<button type="button" onclick={() => openStateModal()} class="btn-ghost text-xs py-1.5 px-3">
					<RotateCcw class="h-3.5 w-3.5" />
					Ubah / Kembalikan State
				</button>
				<a href="/inbox" class="btn-ghost text-xs py-1.5 px-3">
					<Inbox class="h-3.5 w-3.5" />
					Pusat Persetujuan
				</a>
				<button type="button" onclick={() => (showDeleteConfirm = true)} class="btn-danger text-xs py-1.5 px-3">
					<Trash2 class="h-3.5 w-3.5" />
					Hapus
				</button>
			</div>
		{/if}
	</div>

	{#if loading}
		<div class="paper-card p-8 text-center text-sm" style="color: var(--ink-muted);">
			Memuat workbench order...
		</div>
	{:else if !order}
		<div class="paper-card p-10 text-center space-y-2">
			<h1 class="text-lg font-extrabold" style="color: var(--ink-primary);">Order tidak ditemukan</h1>
			<a href="/orders" class="btn-cobalt mt-2 inline-flex">Kembali ke Tim Workers</a>
		</div>
	{:else}
		<!-- Order Summary Header -->
		<div class="paper-card p-5 sm:p-6 space-y-5">
			<div class="flex flex-col md:flex-row md:items-start justify-between gap-4">
				<div class="space-y-1.5">
					<div class="flex flex-wrap items-center gap-2">
						<span class="font-mono text-xs font-extrabold px-2.5 py-1 rounded-lg bg-[#0F172A] text-[#FEF08A]">
							{order.order_code}
						</span>
						<span class="pill-label pill-cobalt uppercase">
							{order.report_type} · {order.package_type === 'paket_lengkap' ? 'Paket Lengkap' : 'Paket Rapi'}
						</span>
						<span class="pill-label" style="background-color: var(--bg-subtle); color: var(--ink-primary);">
							{ORDER_STATUS_META[order.status]?.label ?? order.status}
						</span>
						{#if orderRevisions.length > 0}
							<a
								href="#revision-log"
								class="pill-label bg-[#FEF08A]/70 text-[#0F172A] hover:bg-[#FEF08A] transition-colors inline-flex items-center gap-1"
							>
								<History class="h-3 w-3" />
								Log Revisi: {orderRevisions.length} versi
							</a>
						{/if}
					</div>
					{#if editingClientInfo}
						<form onsubmit={handleSaveClientInfo} class="mt-2 rounded-xl border p-3.5 space-y-2.5 max-w-xl" style="border-color: var(--border-hairline); background-color: var(--bg-elevated);">
							<div class="grid grid-cols-1 sm:grid-cols-2 gap-2.5">
								<label class="block space-y-0.5">
									<span class="text-[10.5px] font-bold uppercase tracking-[0.06em]" style="color: var(--ink-muted);">Nama Klien *</span>
									<input type="text" class="archival-input w-full text-xs py-1.5" bind:value={editClientName} required />
								</label>
								<label class="block space-y-0.5">
									<span class="text-[10.5px] font-bold uppercase tracking-[0.06em]" style="color: var(--ink-muted);">Nomor WA *</span>
									<input type="tel" class="archival-input w-full text-xs py-1.5 font-mono" bind:value={editClientWa} required />
								</label>
								<label class="block space-y-0.5">
									<span class="text-[10.5px] font-bold uppercase tracking-[0.06em]" style="color: var(--ink-muted);">Jurusan / Prodi</span>
									<input type="text" class="archival-input w-full text-xs py-1.5" bind:value={editMajor} placeholder="Mis. Teknik Informatika" />
								</label>
								<label class="block space-y-0.5">
									<span class="text-[10.5px] font-bold uppercase tracking-[0.06em]" style="color: var(--ink-muted);">Nama Instansi / Kampus / Sekolah</span>
									<input type="text" class="archival-input w-full text-xs py-1.5" bind:value={editInstitutionName} placeholder="Mis. Politeknik Negeri Bandung" />
								</label>
							</div>
							<div class="flex items-center justify-end gap-2">
								<button type="button" onclick={() => (editingClientInfo = false)} class="btn-ghost text-xs py-1 px-2.5">Batal</button>
								<button type="submit" disabled={busyAction !== null} class="btn-cobalt text-xs py-1 px-3">
									<Save class="h-3 w-3" />
									{busyAction === 'save-client-info' ? 'Menyimpan...' : 'Simpan Info'}
								</button>
							</div>
						</form>
					{:else}
						<div class="flex flex-wrap items-center gap-2">
							<h1 class="text-2xl sm:text-3xl font-extrabold tracking-[-0.02em]" style="color: var(--ink-primary);">
								{order.client_name}
							</h1>
							<button
								type="button"
								onclick={startEditClientInfo}
								class="btn-ghost text-[11px] py-1 px-2"
								title="Edit nama, WA, jurusan, dan nama instansi"
							>
								<Pencil class="h-3 w-3" />
								Edit Info
							</button>
						</div>
						{#if order.major || order.institution_name}
							<div class="flex flex-wrap items-center gap-2 text-xs">
								{#if order.major}
									<span class="inline-flex items-center gap-1 rounded-full border px-2.5 py-0.5 font-semibold" style="border-color: var(--border-hairline); background-color: var(--bg-elevated); color: var(--ink-secondary);">
										<GraduationCap class="h-3 w-3" />
										{order.major}
									</span>
								{/if}
								{#if order.institution_name}
									<span class="inline-flex items-center gap-1 rounded-full border px-2.5 py-0.5 font-semibold" style="border-color: var(--border-hairline); background-color: var(--bg-elevated); color: var(--ink-secondary);">
										<Building2 class="h-3 w-3" />
										{order.institution_name}
									</span>
								{/if}
							</div>
						{/if}
						<p class="text-xs sm:text-sm" style="color: var(--ink-muted);">
							WA: <strong class="font-mono" style="color: var(--ink-secondary);">{order.client_wa}</strong>
							· Deadline: <strong style="color: var(--ink-secondary);">{formatShortDate(order.deadline_at)}</strong>
							({formatRelativeTime(order.deadline_at)})
						</p>
					{/if}
				</div>

				{#if order.quote_estimate}
					<div class="rounded-xl border px-4 py-3 text-left md:text-right shrink-0 space-y-1.5" style="border-color: var(--accent-soft-border); background-color: var(--accent-soft);">
						<div>
							<p class="text-[10.5px] font-bold uppercase tracking-[0.08em]" style="color: var(--accent-text);">
								Estimasi Harga
							</p>
							<p class="text-xl font-extrabold tabular-nums mt-0.5" style="color: var(--ink-primary);">
								{formatIdr(order.quote_estimate.total_price_idr)}
							</p>
							<p class="text-[11px]" style="color: var(--ink-muted);">
								~{order.quote_estimate.estimated_pages} hal · Urgensi {order.quote_estimate.urgency_level}
							</p>
						</div>
						<button type="button" onclick={openPriceModal} class="btn-ghost text-[11px] py-1 px-2.5 w-full md:w-auto justify-center">
							<SlidersHorizontal class="h-3 w-3" />
							Tweak Harga
						</button>
					</div>
				{:else}
					<button type="button" onclick={openPriceModal} class="btn-ghost text-xs shrink-0 self-start">
						<SlidersHorizontal class="h-3.5 w-3.5" />
						Atur Harga Manual
					</button>
				{/if}
			</div>

			<!-- 7-Step Interactive Pipeline Stepper -->
			<div class="space-y-1.5">
				<div class="grid grid-cols-2 sm:grid-cols-4 lg:grid-cols-7 gap-2">
					{#each pipelineSteps as step, idx (step)}
						<button
							type="button"
							disabled={idx === activeIdx}
							onclick={() => openStateModal(step)}
							title={idx === activeIdx
								? `State aktif: ${ORDER_STATUS_META[step].label}`
								: `Klik untuk pindah/kembalikan ke ${ORDER_STATUS_META[step].label}`}
							class="rounded-xl border px-2.5 py-2 text-center transition-all {idx === activeIdx ? 'cursor-default' : 'cursor-pointer hover:border-[#2563EB]'}"
							style={idx === activeIdx
								? 'background-color: var(--accent); border-color: var(--accent); color: #ffffff;'
								: idx < activeIdx
									? 'background-color: var(--accent-soft); border-color: var(--accent-soft-border); color: var(--accent-text);'
									: 'background-color: var(--bg-elevated); border-color: var(--border-hairline); color: var(--ink-muted);'}
						>
							<p class="text-[10px] font-mono opacity-75">0{idx + 1}</p>
							<p class="text-[11px] font-bold truncate">{ORDER_STATUS_META[step].shortLabel}</p>
						</button>
					{/each}
				</div>
				<p class="text-[11px]" style="color: var(--ink-muted);">
					Tip Eksekutif: klik tahap mana pun di atas untuk memundurkan atau memindahkan state order (versi sebelumnya otomatis diarsipkan ke Log Revisi).
				</p>
			</div>

			<!-- Pending Approvals Banner -->
			{#if pendingPermissions.length > 0}
				<div class="rounded-2xl border p-4 space-y-3 bg-[#FEF08A]/25 border-[#FDE047] dark:bg-[#FEF08A]/10 dark:border-[#FEF08A]/35">
					{#each pendingPermissions as perm (perm.id)}
						<div class="flex flex-col sm:flex-row sm:items-center justify-between gap-3">
							<div class="space-y-0.5">
								<div class="flex flex-wrap items-center gap-2">
									<span class="rounded-full bg-[#FEF08A] text-[#0F172A] px-2 py-0.5 text-[10px] font-extrabold uppercase tracking-[0.06em]">
										{GATE_TYPE_META[perm.gate_type]?.badge ?? perm.gate_type}
									</span>
									<span class="text-sm font-extrabold" style="color: var(--ink-primary);">
										Laporan Tim Menunggu ACC Manager
									</span>
								</div>
								<p class="text-xs" style="color: var(--ink-secondary);">{perm.summary}</p>
							</div>
							<div class="flex items-center gap-2 shrink-0">
								<button
									type="button"
									disabled={busyAction !== null}
									onclick={() => quickDecide(perm.id, 'reject')}
									class="btn-danger text-xs py-1.5 px-3"
								>
									Revisi
								</button>
								<button
									type="button"
									disabled={busyAction !== null}
									onclick={() => quickDecide(perm.id, 'approve')}
									class="btn-cobalt text-xs py-1.5 px-3"
								>
									<CheckCircle2 class="h-3.5 w-3.5" />
									ACC
								</button>
							</div>
						</div>
					{/each}
				</div>
			{/if}
		</div>

		<!-- Main Grid: Workers Panels + Right Sidebar -->
		<div class="grid grid-cols-1 lg:grid-cols-12 gap-6 items-start">
			<div class="lg:col-span-8 space-y-6">
				<!-- GO-TO WA FOLLOW-UP: Revision-aware & dynamic post-deal missing data -->
				{#if followupSummary}
					<section
						id="followup-wa"
						class="paper-card p-5 sm:p-6 space-y-4 scroll-mt-6 border-2"
						style="border-color: {activeFollowupItems.length > 0 ? 'var(--accent-soft-border)' : 'var(--border-hairline)'};"
					>
						<div class="flex flex-wrap items-start justify-between gap-3">
							<div class="space-y-1">
								<div class="flex flex-wrap items-center gap-1.5">
									<span class="text-[11px] font-bold uppercase tracking-[0.08em]" style="color: var(--accent-text);">
										Go-To WA Follow-Up · Pasca-Deal
									</span>
									{#if (followupSummary.source_mode === 'revision_log' || followupSummary.source_mode === 'mixed') && followupSummary.source_revision_number !== null}
										<a
											href="#revision-log"
											class="rounded-full bg-[#FEF08A] text-[#0F172A] px-2 py-0.5 text-[10px] font-extrabold inline-flex items-center gap-1 hover:bg-yellow-200 transition-colors"
										>
											<History class="h-3 w-3" />
											Dari Log Rev #{followupSummary.source_revision_number}
										</a>
									{:else}
										<span class="rounded-full bg-emerald-500/15 text-emerald-700 dark:text-emerald-300 px-2 py-0.5 text-[10px] font-extrabold">
											Live Source of Truth
										</span>
									{/if}
									{#if activeFollowupItems.length > 0}
										<span class="rounded-full px-2 py-0.5 text-[10px] font-extrabold" style="background-color: var(--danger-soft); color: var(--danger);">
											{activeFollowupItems.length} masih kurang
										</span>
									{:else}
										<span class="rounded-full bg-emerald-500/15 text-emerald-700 dark:text-emerald-300 px-2 py-0.5 text-[10px] font-extrabold">
											Semua Terisi
										</span>
									{/if}
									{#if autoResolvedItems.length > 0}
										<span class="rounded-full bg-emerald-500/15 text-emerald-700 dark:text-emerald-300 px-2 py-0.5 text-[10px] font-bold">
											{autoResolvedItems.length} otomatis terisi
										</span>
									{/if}
								</div>
								<h2 class="text-lg font-extrabold" style="color: var(--ink-primary);">
									Follow-Up Data Kurang ke Klien
								</h2>
								<p class="text-xs" style="color: var(--ink-muted);">
									Khusus klien yang sudah deal — daftar ini otomatis menarik kekurangan dari log revisi sebelumnya dan menyaring item yang sudah dilengkapi di catatan atau file terbaru.
								</p>
							</div>
							<div class="flex flex-wrap items-center gap-2 shrink-0">
								{#if hasManualFollowupOverrides}
									<button
										type="button"
										onclick={resetFollowupOverrides}
										class="btn-ghost text-xs py-1.5 px-3"
									>
										<RotateCcw class="h-3.5 w-3.5" />
										Reset Pilihan
									</button>
								{/if}
								<button
									type="button"
									onclick={openScoutModal}
									class="btn-ghost text-xs py-1.5 px-3"
									title="Minta Divisi Scout mencari profil perusahaan / instansi untuk melengkapi data"
								>
									<Radar class="h-3.5 w-3.5" style="color: #0284C7;" />
									Minta Scout
								</button>
								<button
									type="button"
									onclick={jumpToSourceOfTruth}
									class="btn-ghost text-xs py-1.5 px-3"
								>
									<Pencil class="h-3.5 w-3.5" />
									Lengkapi Data
								</button>
							</div>
						</div>

						{#if pendingFollowupItems.length > 0}
							<div class="space-y-1.5">
								<p class="text-[10.5px] font-bold uppercase tracking-[0.08em]" style="color: var(--ink-muted);">
									Checklist Data Belum Lengkap ({pendingFollowupItems.length})
								</p>
								<div class="space-y-1.5 max-h-72 overflow-y-auto pr-1 sidebar-scroll">
									{#each pendingFollowupItems as item (item.id)}
										<label
											class="rounded-xl border px-3 py-2 flex items-start gap-2.5 text-xs cursor-pointer transition-colors"
											style="border-color: var(--border-hairline); background-color: {isItemIncludedInFollowup(item) ? 'var(--bg-elevated)' : 'var(--bg-subtle)'};"
										>
											<input
												type="checkbox"
												checked={isItemIncludedInFollowup(item)}
												onchange={() => toggleFollowupItem(item)}
												class="mt-0.5 rounded border-slate-400 text-[#2563EB] focus:ring-[#2563EB] shrink-0"
											/>
											<div class="min-w-0 flex-1 space-y-0.5">
												<div class="flex flex-wrap items-center gap-1.5">
													<span
														class="font-semibold {isItemIncludedInFollowup(item) ? '' : 'line-through opacity-60'}"
														style="color: var(--ink-primary);"
													>
														{item.label}
													</span>
													<span
														class="rounded px-1.5 py-0.5 text-[9.5px] font-bold shrink-0 {item.source_kind.startsWith('revision_') ? 'bg-[#FEF08A] text-[#0F172A]' : ''}"
														style={item.source_kind.startsWith('revision_')
															? ''
															: 'background-color: var(--bg-subtle); color: var(--ink-secondary);'}
													>
														{item.source_label}
													</span>
												</div>
												{#if !isItemIncludedInFollowup(item)}
													<p class="text-[10.5px] italic" style="color: var(--ink-muted);">
														Di-skip dari pesan WA
													</p>
												{/if}
											</div>
										</label>
									{/each}
								</div>
							</div>
						{/if}

						{#if autoResolvedItems.length > 0}
							<div class="rounded-xl border overflow-hidden" style="border-color: var(--border-hairline); background-color: var(--bg-elevated);">
								<button
									type="button"
									onclick={() => (showResolvedFollowup = !showResolvedFollowup)}
									class="w-full px-3.5 py-2.5 flex items-center justify-between gap-2 text-xs font-bold cursor-pointer hover:opacity-85 transition-opacity"
									style="color: var(--success);"
								>
									<span class="inline-flex items-center gap-1.5">
										<CheckCircle2 class="h-3.5 w-3.5 shrink-0" />
										Sudah Terisi Otomatis ({autoResolvedItems.length})
									</span>
									{#if showResolvedFollowup}
										<ChevronUp class="h-3.5 w-3.5" />
									{:else}
										<ChevronDown class="h-3.5 w-3.5" />
									{/if}
								</button>
								{#if showResolvedFollowup}
									<div class="border-t p-2.5 space-y-1.5" style="border-color: var(--border-hairline); background-color: var(--bg-surface);">
										{#each autoResolvedItems as item (item.id)}
											<label
												class="rounded-lg border px-3 py-2 flex items-start justify-between gap-2.5 text-xs cursor-pointer"
												style="border-color: var(--border-hairline); background-color: var(--bg-elevated);"
											>
												<div class="flex items-start gap-2 min-w-0">
													<CheckCircle2 class="h-3.5 w-3.5 shrink-0 mt-0.5 text-emerald-600 dark:text-emerald-400" />
													<div class="space-y-0.5 min-w-0">
														<p class="font-semibold {isItemIncludedInFollowup(item) ? '' : 'opacity-85'}" style="color: var(--ink-primary);">
															{item.label}
														</p>
														{#if item.resolved_reason}
															<p class="text-[10.5px]" style="color: var(--success);">
																{item.resolved_reason}
															</p>
														{/if}
													</div>
												</div>
												<div class="flex items-center gap-1.5 shrink-0 text-[10.5px] font-semibold" style="color: var(--ink-muted);">
													<input
														type="checkbox"
														checked={isItemIncludedInFollowup(item)}
														onchange={() => toggleFollowupItem(item)}
														class="rounded border-slate-400 text-[#2563EB] focus:ring-[#2563EB]"
													/>
													<span>Tanyakan lagi</span>
												</div>
											</label>
										{/each}
									</div>
								{/if}
							</div>
						{/if}

						{#if activeFollowupItems.length > 0}
							<div class="rounded-xl border border-[#334155] bg-[#0F172A] text-slate-100 p-4 space-y-3">
								<div class="flex flex-wrap items-center justify-between gap-2">
									<span class="flex items-center gap-1.5 text-[11px] font-bold uppercase tracking-[0.08em] text-[#FEF08A]">
										<MessageSquare class="h-3.5 w-3.5" />
										Pesan WA Follow-Up (Khusus Data Kurang)
									</span>
									<div class="flex flex-wrap items-center gap-2">
										{#if editingFollowupWa}
											<button
												type="button"
												onclick={() => {
													editingFollowupWa = false;
													customFollowupWaText = '';
												}}
												class="rounded-lg border border-[#334155] bg-[#1E293B] px-2.5 py-1 text-xs font-semibold text-white hover:bg-slate-700 cursor-pointer inline-flex items-center gap-1"
											>
												<RotateCcw class="h-3 w-3 text-[#93C5FD]" />
												Reset Otomatis
											</button>
										{:else}
											<button
												type="button"
												onclick={startEditFollowupWa}
												class="rounded-lg border border-[#334155] bg-[#1E293B] px-2.5 py-1 text-xs font-semibold text-white hover:bg-slate-700 cursor-pointer inline-flex items-center gap-1"
											>
												<Pencil class="h-3 w-3 text-[#93C5FD]" />
												Edit
											</button>
										{/if}
										<button
											type="button"
											onclick={handleCopyFollowupWa}
											class="rounded-lg border border-[#334155] bg-[#1E293B] px-2.5 py-1 text-xs font-semibold text-white hover:bg-slate-700 cursor-pointer inline-flex items-center gap-1"
										>
											<Copy class="h-3 w-3 text-[#FEF08A]" />
											{copiedFollowupWa ? 'Tersalin!' : 'Salin Pesan'}
										</button>
										<a
											href={isWaLinkTooLong(effectiveFollowupWaText)
												? toWaLink(order.client_wa)
												: toWaLink(order.client_wa, effectiveFollowupWaText)}
											target="_blank"
											rel="noopener noreferrer"
											onclick={() => handleOpenWaClick(effectiveFollowupWaText)}
											class="btn-cobalt text-xs py-1 px-2.5"
										>
											Buka WhatsApp
											<ExternalLink class="h-3 w-3" />
										</a>
									</div>
								</div>

								{#if isWaLinkTooLong(effectiveFollowupWaText)}
									<div class="rounded-lg border border-[#FDE047]/45 bg-[#FEF08A]/10 px-3 py-1.5 text-[11px] leading-snug text-[#FEF08A]">
										Pesan ini melebihi batas URL <code>wa.me</code> — klik <strong>Salin Pesan</strong> atau <strong>Buka WhatsApp</strong> agar seluruh isi disalin utuh ke clipboard (tinggal tempel/Ctrl+V di chat).
									</div>
								{/if}

								{#if editingFollowupWa}
									<textarea
										rows="8"
										class="w-full rounded-lg border border-[#334155] bg-[#1E293B] p-3 text-xs leading-relaxed text-slate-100 focus:outline-none focus:border-[#60A5FA]"
										bind:value={customFollowupWaText}
									></textarea>
								{:else}
									<pre class="whitespace-pre-wrap font-sans text-xs leading-relaxed text-slate-200 max-h-[420px] overflow-y-auto sidebar-scroll pr-1">{effectiveFollowupWaText}</pre>
								{/if}
							</div>
						{:else}
							<div class="rounded-xl border border-emerald-500/35 bg-emerald-500/10 px-4 py-3 flex items-center gap-2.5 text-xs font-semibold text-emerald-800 dark:text-emerald-200">
								<CheckCircle2 class="h-4 w-4 shrink-0 text-emerald-600 dark:text-emerald-400" />
								<span>Semua data kurang sudah terisi — tidak ada poin tersisa untuk di-follow up ke klien.</span>
							</div>
						{/if}
					</section>
				{/if}

				<!-- PANEL 1: Workers — Estimator & Panduan -->
				<section class="paper-card p-5 sm:p-6 space-y-4">
					<div class="flex flex-wrap items-center justify-between gap-3">
						<div>
							<p class="text-[11px] font-bold uppercase tracking-[0.08em]" style="color: var(--accent-text);">
								Tahap 1 · Workers (Estimator &amp; Panduan)
							</p>
							<h2 class="text-lg font-extrabold" style="color: var(--ink-primary);">
								Guideline Extractor &amp; Quote Co-pilot
							</h2>
						</div>
						<button
							type="button"
							disabled={busyAction !== null}
							onclick={() =>
								runAction(
									'agent1',
									() => api.runOrderExtractQuote(order!.id),
									'Workers selesai menganalisis panduan & mengirim quote ke Notifikasi!'
								)}
							class="btn-ghost text-xs py-1.5 px-3"
						>
							<Play class="h-3.5 w-3.5" />
							{busyAction === 'agent1' ? 'Menganalisis...' : 'Minta Workers Analisis Ulang'}
						</button>
					</div>

					{#if order.extracted_guideline}
						<div class="grid grid-cols-2 sm:grid-cols-4 gap-2.5 text-xs">
							<div class="rounded-xl border p-3" style="border-color: var(--border-hairline); background-color: var(--bg-elevated);">
								<p class="text-[10px] font-bold uppercase tracking-[0.06em]" style="color: var(--ink-muted);">Margin (T-L-B-R)</p>
								<p class="font-mono font-extrabold text-sm mt-0.5" style="color: var(--ink-primary);">
									{order.extracted_guideline.margin_cm.top}-{order.extracted_guideline.margin_cm.left}-{order.extracted_guideline.margin_cm.bottom}-{order.extracted_guideline.margin_cm.right} cm
								</p>
							</div>
							<div class="rounded-xl border p-3" style="border-color: var(--border-hairline); background-color: var(--bg-elevated);">
								<p class="text-[10px] font-bold uppercase tracking-[0.06em]" style="color: var(--ink-muted);">Kertas</p>
								<p class="font-mono font-extrabold text-sm mt-0.5" style="color: var(--ink-primary);">
									{order.extracted_guideline.paper_size}
								</p>
							</div>
							<div class="rounded-xl border p-3" style="border-color: var(--border-hairline); background-color: var(--bg-elevated);">
								<p class="text-[10px] font-bold uppercase tracking-[0.06em]" style="color: var(--ink-muted);">Tipografi</p>
								<p class="font-extrabold text-xs mt-0.5" style="color: var(--ink-primary);">
									{order.extracted_guideline.font_family} {order.extracted_guideline.font_size}pt
								</p>
							</div>
							<div class="rounded-xl border p-3" style="border-color: var(--border-hairline); background-color: var(--bg-elevated);">
								<p class="text-[10px] font-bold uppercase tracking-[0.06em]" style="color: var(--ink-muted);">Spasi Baris</p>
								<p class="font-mono font-extrabold text-sm mt-0.5" style="color: var(--ink-primary);">
									{order.extracted_guideline.line_spacing}x
								</p>
							</div>
						</div>

						<div class="grid grid-cols-1 sm:grid-cols-2 gap-3 text-xs">
							<div class="rounded-xl border p-3 space-y-1.5" style="border-color: var(--border-hairline); background-color: var(--bg-elevated);">
								<p class="font-bold uppercase tracking-[0.06em] text-[10px]" style="color: var(--ink-muted);">
									Bagian Romawi (i, ii, iii)
								</p>
								<div class="flex flex-wrap gap-1">
									{#each order.extracted_guideline.roman_sections as sec, idx (`${idx}-${sec}`)}
										<span class="rounded px-2 py-0.5 font-semibold" style="background-color: var(--bg-subtle); color: var(--ink-primary);">
											{sec}
										</span>
									{/each}
								</div>
								<p class="pt-1 text-[11px]" style="color: var(--ink-muted);">
									Angka Arab (1, 2, 3) mulai dari: <strong style="color: var(--ink-primary);">{order.extracted_guideline.arabic_start_chapter}</strong>
								</p>
							</div>

							<div class="rounded-xl border p-3 space-y-1.5" style="border-color: var(--border-hairline); background-color: var(--bg-elevated);">
								<p class="font-bold uppercase tracking-[0.06em] text-[10px]" style="color: var(--ink-muted);">
									Bab Wajib ({order.extracted_guideline.required_chapters.length})
								</p>
								<ul class="space-y-0.5 list-disc list-inside" style="color: var(--ink-secondary);">
									{#each order.extracted_guideline.required_chapters as ch, idx (`${idx}-${ch}`)}
										<li>{ch}</li>
									{/each}
								</ul>
							</div>
						</div>

						{#if order.extracted_guideline.missing_materials.length > 0}
							<div class="rounded-xl border p-3 text-xs space-y-1" style="background-color: var(--danger-soft); border-color: var(--danger-border); color: var(--danger);">
								<p class="font-bold flex items-center gap-1.5">
									<AlertTriangle class="h-3.5 w-3.5" />
									Bahan Belum Lengkap Terdeteksi:
								</p>
								<ul class="list-disc list-inside space-y-0.5">
									{#each order.extracted_guideline.missing_materials as m, idx (`${idx}-${m}`)}
										<li>{m}</li>
									{/each}
								</ul>
							</div>
						{/if}
					{/if}

					{#if order.quote_estimate}
						<div class="rounded-xl border p-4 space-y-2.5" style="border-color: var(--border-hairline); background-color: var(--bg-elevated);">
							<div class="flex flex-wrap items-center justify-between gap-2">
								<p class="text-[11px] font-bold uppercase tracking-[0.08em]" style="color: var(--ink-muted);">
									Rincian Estimasi Harga
								</p>
								<button type="button" onclick={openPriceModal} class="btn-ghost text-[11px] py-1 px-2.5">
									<SlidersHorizontal class="h-3 w-3" />
									Tweak Harga
								</button>
							</div>
							<div class="divide-y text-xs" style="border-color: var(--border-hairline);">
								{#each order.quote_estimate.breakdown as item, idx (`${idx}-${item.label}`)}
									<div class="py-1.5 flex items-center justify-between gap-2">
										<span style="color: var(--ink-secondary);">{item.label}</span>
										<span class="font-mono font-bold tabular-nums" style="color: var(--ink-primary);">
											{formatIdr(item.amount_idr)}
										</span>
									</div>
								{/each}
								<div class="pt-2 flex items-center justify-between gap-2 text-sm font-extrabold">
									<span style="color: var(--ink-primary);">Total Estimasi</span>
									<span class="font-mono tabular-nums" style="color: var(--accent-text);">
										{formatIdr(order.quote_estimate.total_price_idr)}
									</span>
								</div>
							</div>
							<p class="text-[11px]" style="color: var(--ink-muted);">{order.quote_estimate.rationale}</p>
						</div>
					{/if}

					{#if order.wa_reply_draft !== null}
						<div class="rounded-xl border border-[#334155] bg-[#0F172A] text-slate-100 p-4 space-y-3">
							<div class="flex flex-wrap items-center justify-between gap-2">
								<span class="flex items-center gap-1.5 text-[11px] font-bold uppercase tracking-[0.08em] text-[#93C5FD]">
									<MessageSquare class="h-3.5 w-3.5" />
									Draft Balasan WA Awal (Quote &amp; Penawaran)
								</span>
								<div class="flex flex-wrap items-center gap-2">
									{#if !editingWaDraft}
										<button type="button" onclick={startEditWaDraft} class="rounded-lg border border-[#334155] bg-[#1E293B] px-2.5 py-1 text-xs font-semibold text-white hover:bg-slate-700 cursor-pointer inline-flex items-center gap-1">
											<Pencil class="h-3 w-3 text-[#93C5FD]" />
											Edit
										</button>
									{/if}
									<button type="button" onclick={handleCopyWa} class="rounded-lg border border-[#334155] bg-[#1E293B] px-2.5 py-1 text-xs font-semibold text-white hover:bg-slate-700 cursor-pointer inline-flex items-center gap-1">
										<Copy class="h-3 w-3 text-[#FEF08A]" />
										{copiedWa ? 'Disalin!' : 'Salin Draft'}
									</button>
									<a
										href={isWaLinkTooLong(editingWaDraft ? editWaDraftText : effectiveWaReplyDraft)
											? toWaLink(order.client_wa)
											: toWaLink(order.client_wa, editingWaDraft ? editWaDraftText : effectiveWaReplyDraft)}
										target="_blank"
										rel="noopener noreferrer"
										onclick={() =>
											handleOpenWaClick(editingWaDraft ? editWaDraftText : effectiveWaReplyDraft)}
										class="btn-cobalt text-xs py-1 px-2.5"
									>
										Buka WhatsApp
										<ExternalLink class="h-3 w-3" />
									</a>
								</div>
							</div>

							{#if (waDraftHasFalseComplete || waDraftMissingOutlineItems) && !editingWaDraft}
								<div class="rounded-lg border border-[#FDE047]/60 bg-[#FEF08A]/15 px-3 py-2 flex flex-wrap items-center justify-between gap-2 text-[11.5px] text-[#FEF08A]">
									<span class="flex items-center gap-1.5 font-semibold">
										<AlertTriangle class="h-3.5 w-3.5 shrink-0" />
										Disinkronkan otomatis dengan {allPendingClientItems.length} poin data kosong / kuning di Outline
									</span>
									<button
										type="button"
										disabled={busyAction === 'save-wa'}
										onclick={() => handleSaveWaDraft(effectiveWaReplyDraft)}
										class="rounded-md bg-[#FEF08A] text-[#0F172A] px-2.5 py-1 text-[11px] font-extrabold hover:bg-yellow-200 cursor-pointer shrink-0"
									>
										{busyAction === 'save-wa' ? 'Menyimpan...' : 'Simpan Sinkronisasi'}
									</button>
								</div>
							{/if}

							{#if editingWaDraft}
								<div class="space-y-2.5">
									<textarea
										rows="9"
										class="w-full rounded-lg border border-[#334155] bg-[#1E293B] p-3 text-xs leading-relaxed text-slate-100 focus:outline-none focus:border-[#60A5FA]"
										bind:value={editWaDraftText}
									></textarea>
									<div class="flex justify-end gap-2">
										<button type="button" onclick={() => (editingWaDraft = false)} class="rounded-lg border border-[#334155] bg-[#1E293B] px-3 py-1 text-xs font-semibold text-slate-200 hover:bg-slate-700 cursor-pointer">
											Batal
										</button>
										<button
											type="button"
											disabled={busyAction === 'save-wa'}
											onclick={() => handleSaveWaDraft(editWaDraftText)}
											class="btn-cobalt text-xs py-1 px-3"
										>
											<Save class="h-3 w-3" />
											{busyAction === 'save-wa' ? 'Menyimpan...' : 'Simpan Draft'}
										</button>
									</div>
								</div>
							{:else}
								<pre class="whitespace-pre-wrap font-sans text-xs leading-relaxed text-slate-200">{effectiveWaReplyDraft}</pre>
							{/if}
						</div>
					{/if}
				</section>

				<!-- PANEL 2: Workers — Penyusun & .docx Builder -->
				<section class="paper-card p-5 sm:p-6 space-y-4">
					<div class="flex flex-wrap items-center justify-between gap-3">
						<div>
							<div class="flex flex-wrap items-center gap-2">
								<p class="text-[11px] font-bold uppercase tracking-[0.08em]" style="color: var(--accent-text);">
									Tahap 2 · Workers (Penyusun &amp; .docx Builder)
								</p>
								<span class="rounded-full bg-emerald-500/15 text-emerald-700 dark:text-emerald-300 px-2 py-0.5 text-[9.5px] font-extrabold uppercase tracking-[0.06em]">
									Source of Truth · Terbaru
								</span>
							</div>
							<h2 class="text-lg font-extrabold" style="color: var(--ink-primary);">
								Outline &amp; Programmatic .docx Builder
							</h2>
						</div>
						<div class="flex flex-wrap items-center gap-2">
							<button
								type="button"
								disabled={busyAction !== null}
								onclick={() =>
									runAction(
										'outline',
										() => api.runOrderGenerateOutline(order!.id),
										'Outline dari Workers sudah siap & menunggu ACC kamu!'
									)}
								class="btn-ghost text-xs py-1.5 px-3"
							>
								<Sparkles class="h-3.5 w-3.5" />
								{busyAction === 'outline' ? 'Menyusun...' : 'Tahap 1: Minta Outline'}
							</button>
							<button
								type="button"
								disabled={busyAction !== null || !canBuildDocx}
								onclick={() =>
									runAction(
										'docx',
										() => api.runOrderBuildDocx(order!.id),
										'Workers selesai menyusun draft & merakit file .docx!'
									)}
								class="btn-cobalt text-xs py-1.5 px-3"
							>
								<FileText class="h-3.5 w-3.5" />
								{busyAction === 'docx' ? 'Merakit .docx...' : 'Tahap 2: Rakit .docx'}
							</button>
						</div>
					</div>

					{#if !canBuildDocx}
						<div class="rounded-xl border p-3.5 flex items-start gap-2.5 text-xs bg-[#FEF08A]/20 border-[#FDE047] dark:bg-[#FEF08A]/10 dark:border-[#FEF08A]/30" style="color: var(--ink-primary);">
							<Lock class="h-4 w-4 shrink-0 mt-0.5" />
							<p>
								<strong>Gerbang Outline Terkunci:</strong> Minta outline dari Workers dulu, lalu klik <strong>ACC</strong> di Notifikasi kanan atas (atau banner atas) sebelum Workers boleh merakit file <code>.docx</code>.
							</p>
						</div>
					{/if}

					{#if order.outline && order.outline.length > 0}
						<div class="space-y-2.5">
							<p class="text-[11px] font-bold uppercase tracking-[0.08em]" style="color: var(--ink-muted);">
								Struktur Outline ({order.outline.length} Bagian/BAB)
							</p>
							<div class="space-y-2">
								{#each order.outline as ch, chIdx (`${ch.number}-${ch.title}-${chIdx}`)}
									<div class="rounded-xl border p-3.5 space-y-2" style="border-color: var(--border-hairline); background-color: var(--bg-elevated);">
										<div class="flex flex-wrap items-center justify-between gap-2">
											<h3 class="text-sm font-extrabold" style="color: var(--ink-primary);">
												{ch.title}
											</h3>
											<span class="rounded-full px-2 py-0.5 text-[10px] font-mono font-bold uppercase" style="background-color: var(--bg-subtle); color: var(--ink-secondary);">
												{ch.numbering_type === 'roman' ? 'Romawi (i, ii, iii)' : 'Arab (1, 2, 3)'}
											</span>
										</div>
										<div class="space-y-1.5 pl-2">
											{#each ch.subsections as sub, sIdx (`${sIdx}-${sub.title}`)}
												<div class="text-xs">
													<p class="font-bold" style="color: var(--ink-secondary);">{sub.title}</p>
													<ul class="list-disc list-inside text-[11px] mt-0.5 space-y-0.5" style="color: var(--ink-muted);">
														{#each sub.bullet_points as b, bIdx (`${bIdx}-${b}`)}
															<li>{b}</li>
														{/each}
													</ul>
													{#if sub.needs_confirmation_items.length > 0}
														<div class="flex flex-wrap gap-1 mt-1">
															{#each sub.needs_confirmation_items as item, iIdx (`${iIdx}-${item}`)}
																<span class="rounded px-1.5 py-0.5 text-[10px] font-bold bg-[#FEF08A] text-[#0F172A]">
																	[PERLU KONFIRMASI: {item}]
																</span>
															{/each}
														</div>
													{/if}
												</div>
											{/each}
										</div>
									</div>
								{/each}
							</div>
						</div>
					{/if}

					{#if outlineConfirmationItems.length > 0}
						<a
							href="#followup-wa"
							class="rounded-xl border px-3.5 py-2.5 flex flex-wrap items-center justify-between gap-2 text-xs font-semibold hover:border-[#2563EB] transition-colors bg-[#FEF08A]/20 border-[#FDE047] dark:bg-[#FEF08A]/10 dark:border-[#FEF08A]/30"
							style="color: var(--ink-primary);"
						>
							<span class="inline-flex items-center gap-1.5">
								<AlertTriangle class="h-3.5 w-3.5 shrink-0 text-amber-600 dark:text-amber-400" />
								{outlineConfirmationItems.length} poin konfirmasi Outline digabungkan dinamis ke Go-To WA Follow-Up di atas
							</span>
							<span class="font-bold shrink-0" style="color: var(--accent-text);">Lihat di atas ↑</span>
						</a>
					{/if}

					{#if order.generated_docx_filename}
						<div class="rounded-2xl border p-4 flex flex-col sm:flex-row sm:items-center justify-between gap-3" style="border-color: var(--accent-soft-border); background-color: var(--accent-soft);">
							<div class="space-y-0.5">
								<p class="text-[11px] font-bold uppercase tracking-[0.08em]" style="color: var(--accent-text);">
									File Word Asli Siap Download
								</p>
								<p class="font-mono text-sm font-extrabold" style="color: var(--ink-primary);">
									{order.generated_docx_filename}
								</p>
								<p class="text-xs" style="color: var(--ink-muted);">
									{formatBytes(order.generated_docx_size_bytes ?? 0)} · Heading 1/2 + TOC Otomatis + Section Break Romawi/Arab
								</p>
							</div>
							<button type="button" onclick={handleDownloadDocx} disabled={busyAction === 'download'} class="btn-cobalt shrink-0">
								<Download class="h-4 w-4" />
								{busyAction === 'download' ? 'Mengunduh...' : 'Download .docx'}
							</button>
						</div>
					{/if}

					{#if order.draft_sections && order.draft_sections.length > 0}
						<div class="space-y-2">
							<p class="text-[11px] font-bold uppercase tracking-[0.08em]" style="color: var(--ink-muted);">
								Preview Isi Draft (Tanda Stabilo = Data Perlu Konfirmasi Klien)
							</p>
							<div class="rounded-xl border p-4 max-h-96 overflow-y-auto space-y-4 text-xs leading-relaxed" style="border-color: var(--border-hairline); background-color: var(--bg-surface);">
								{#each order.draft_sections as sec, sIdx (`draft-${sec.number}-${sec.title}-${sIdx}`)}
									<div class="space-y-2">
										<h3 class="text-sm font-extrabold border-b pb-1" style="color: var(--ink-primary); border-color: var(--border-hairline);">
											{sec.title}
										</h3>
										{#each sec.subsections as sub, subIdx (`draft-sub-${subIdx}-${sub.title}`)}
											<div class="space-y-1">
												<h4 class="font-bold" style="color: var(--ink-secondary);">{sub.title}</h4>
												{#each sub.paragraphs as p, idx (`p-${idx}`)}
													<p style="color: var(--ink-primary);">
														{#each splitMarkers(p) as seg, sIdx (`s-${sIdx}`)}
															{#if seg.highlight}
																<mark class="rounded bg-[#FEF08A] text-[#0F172A] px-1 py-0.5 font-bold">{seg.text}</mark>
															{:else}
																{seg.text}
															{/if}
														{/each}
													</p>
												{/each}
											</div>
										{/each}
									</div>
								{/each}
							</div>
						</div>
					{/if}
				</section>

				<!-- PANEL 3: Workers — QA & Proofreader -->
				<section class="paper-card p-5 sm:p-6 space-y-4">
					<div class="flex flex-wrap items-center justify-between gap-3">
						<div>
							<div class="flex flex-wrap items-center gap-2">
								<p class="text-[11px] font-bold uppercase tracking-[0.08em]" style="color: var(--accent-text);">
									Tahap 3 · Workers (QA &amp; Proofreader)
								</p>
								<span class="rounded-full bg-emerald-500/15 text-emerald-700 dark:text-emerald-300 px-2 py-0.5 text-[9.5px] font-extrabold uppercase tracking-[0.06em]">
									Source of Truth · Terbaru
								</span>
							</div>
							<h2 class="text-lg font-extrabold" style="color: var(--ink-primary);">
								QA Reviewer &amp; Checklist Manager
							</h2>
						</div>
						<button
							type="button"
							disabled={busyAction !== null || !order.draft_sections}
							onclick={() =>
								runAction(
									'qa',
									() => api.runOrderQa(order!.id),
									'Laporan audit QA dari Workers sudah dikirim ke Notifikasi!'
								)}
							class="btn-cobalt text-xs py-1.5 px-3"
						>
							<FileCheck2 class="h-3.5 w-3.5" />
							{busyAction === 'qa' ? 'Mengaudit...' : 'Minta Audit QA'}
						</button>
					</div>

					{#if order.qa_report}
						<div class="flex flex-col sm:flex-row sm:items-center gap-4 rounded-xl border p-4" style="border-color: var(--border-hairline); background-color: var(--bg-elevated);">
							<div class="rounded-2xl bg-[#0F172A] text-white px-5 py-3 text-center shrink-0">
								<p class="text-[10px] font-bold uppercase tracking-[0.08em] text-[#93C5FD]">Skor QA</p>
								<p class="text-3xl font-extrabold tabular-nums text-[#FEF08A]">{order.qa_report.score}</p>
							</div>
							<div class="space-y-1 text-xs">
								<p class="font-extrabold text-sm" style="color: var(--ink-primary);">
									{order.qa_report.passed ? 'Lolos Standar QA Awal' : 'Perlu Perhatian Eksekutif Sebelum Kirim'}
								</p>
								<p style="color: var(--ink-secondary);">{order.qa_report.summary}</p>
							</div>
						</div>

						<!-- Checklist -->
						<div class="space-y-1.5">
							{#each order.qa_report.checklist as item, idx (`chk-${idx}-${item.label}`)}
								<div class="rounded-xl border px-3.5 py-2.5 flex items-start gap-2.5 text-xs" style="border-color: var(--border-hairline); background-color: var(--bg-surface);">
									{#if item.passed}
										<CheckCircle2 class="h-4 w-4 shrink-0 mt-0.5 text-emerald-600 dark:text-emerald-400" />
									{:else}
										<AlertTriangle class="h-4 w-4 shrink-0 mt-0.5 text-amber-500" />
									{/if}
									<div>
										<p class="font-bold" style="color: var(--ink-primary);">{item.label}</p>
										<p style="color: var(--ink-muted);">{item.detail}</p>
									</div>
								</div>
							{/each}
						</div>

						<div class="grid grid-cols-1 sm:grid-cols-2 gap-3 text-xs">
							<div class="rounded-xl border p-3 space-y-1.5" style="border-color: var(--border-hairline); background-color: var(--bg-elevated);">
								<p class="font-bold uppercase text-[10px] tracking-[0.06em]" style="color: var(--ink-muted);">
									Typo &amp; Kata Terlarang ({order.qa_report.typos.length})
								</p>
								{#if order.qa_report.typos.length === 0}
									<p style="color: var(--success);">Bersih, tidak ada typo kritis.</p>
								{:else}
									{#each order.qa_report.typos as t, idx (`typo-${idx}-${t.location}`)}
										<p style="color: var(--ink-secondary);">
											<strong style="color: var(--ink-primary);">{t.location}:</strong> {t.issue} — {t.suggestion}
										</p>
									{/each}
								{/if}
							</div>

							<div class="rounded-xl border p-3 space-y-1.5" style="border-color: var(--border-hairline); background-color: var(--bg-elevated);">
								<p class="font-bold uppercase text-[10px] tracking-[0.06em]" style="color: var(--ink-muted);">
									Konsistensi Istilah ({order.qa_report.term_consistency.length})
								</p>
								{#if order.qa_report.term_consistency.length === 0}
									<p style="color: var(--success);">Istilah &amp; gaya bahasa konsisten.</p>
								{:else}
									{#each order.qa_report.term_consistency as tc, idx (`tc-${idx}-${tc.location}`)}
										<p style="color: var(--ink-secondary);">
											<strong style="color: var(--ink-primary);">{tc.location}:</strong> {tc.issue} — {tc.suggestion}
										</p>
									{/each}
								{/if}
							</div>

							<div class="rounded-xl border p-3 space-y-1.5" style="border-color: var(--border-hairline); background-color: var(--bg-elevated);">
								<p class="font-bold uppercase text-[10px] tracking-[0.06em]" style="color: var(--ink-muted);">
									Kelengkapan Bab vs Panduan ({order.qa_report.chapter_completeness.length})
								</p>
								{#if order.qa_report.chapter_completeness.length === 0}
									<p style="color: var(--ink-muted);">Belum ada daftar bab wajib.</p>
								{:else}
									<div class="space-y-1">
										{#each order.qa_report.chapter_completeness as ch, idx (`cc-${idx}-${ch.required_chapter}`)}
											<div class="flex items-start gap-1.5">
												{#if ch.present}
													<CheckCircle2 class="h-3.5 w-3.5 shrink-0 mt-0.5 text-emerald-600 dark:text-emerald-400" />
												{:else}
													<AlertTriangle class="h-3.5 w-3.5 shrink-0 mt-0.5 text-amber-500" />
												{/if}
												<p style="color: var(--ink-secondary);">
													<strong style="color: var(--ink-primary);">{ch.required_chapter}:</strong> {ch.note}
												</p>
											</div>
										{/each}
									</div>
								{/if}
							</div>

							<div class="rounded-xl border p-3 space-y-1.5" style="border-color: var(--border-hairline); background-color: var(--bg-elevated);">
								<p class="font-bold uppercase text-[10px] tracking-[0.06em]" style="color: var(--ink-muted);">
									Marker Konfirmasi Tersisa ({order.qa_report.confirmation_markers.length})
								</p>
								{#if order.qa_report.confirmation_markers.length === 0}
									<p style="color: var(--success);">Semua data sudah lengkap.</p>
								{:else}
									{#each order.qa_report.confirmation_markers as cm, idx (`cm-${idx}`)}
										<p style="color: var(--ink-secondary);">
											<mark class="rounded bg-[#FEF08A] text-[#0F172A] px-1 font-bold">{cm.location}</mark> {cm.issue}
										</p>
									{/each}
								{/if}
							</div>
						</div>

						{#if qaPreviewFiles.length > 0}
							<div class="rounded-xl border p-3.5 space-y-2.5" style="border-color: var(--border-hairline); background-color: var(--bg-elevated);">
								<p class="font-bold uppercase text-[10px] tracking-[0.06em]" style="color: var(--ink-muted);">
									Preview Visual Halaman ({qaPreviewFiles.length} hal)
								</p>
								<div class="sidebar-scroll flex gap-3 overflow-x-auto pb-2">
									{#each qaPreviewFiles as pf, idx (pf.id)}
										<a
											href={pf.url}
											target="_blank"
											rel="noopener noreferrer"
											class="shrink-0 rounded-xl border overflow-hidden hover:border-[#2563EB] transition-colors bg-white"
											style="border-color: var(--border-hairline);"
											title={`Buka ${pf.filename}`}
										>
											<img src={pf.url} alt={`Preview halaman ${idx + 1}`} class="h-36 w-auto object-contain block" loading="lazy" />
											<span class="block text-center text-[10px] font-bold py-1" style="color: var(--ink-secondary); background-color: var(--bg-subtle);">
												Hal {idx + 1}
											</span>
										</a>
									{/each}
								</div>
							</div>
						{/if}

						{#if order.qa_report.confirmation_markers.length > 0}
							<a
								href="#followup-wa"
								class="rounded-xl border px-3.5 py-2.5 flex flex-wrap items-center justify-between gap-2 text-xs font-semibold hover:border-[#2563EB] transition-colors bg-[#FEF08A]/20 border-[#FDE047] dark:bg-[#FEF08A]/10 dark:border-[#FEF08A]/30"
								style="color: var(--ink-primary);"
							>
								<span class="inline-flex items-center gap-1.5">
									<AlertTriangle class="h-3.5 w-3.5 shrink-0 text-amber-600 dark:text-amber-400" />
									{order.qa_report.confirmation_markers.length} marker konfirmasi QA digabungkan dinamis ke Go-To WA Follow-Up di atas
								</span>
								<span class="font-bold shrink-0" style="color: var(--accent-text);">Lihat di atas ↑</span>
							</a>
						{/if}
					{:else}
						<p class="text-xs" style="color: var(--ink-muted);">
							Build file <code>.docx</code> terlebih dahulu untuk menjalankan audit QA otomatis.
						</p>
					{/if}
				</section>

				<!-- REVISION LOG: Immutable Archives Across Multiple Preview Cycles -->
				<section id="revision-log" class="paper-card p-5 sm:p-6 space-y-4 scroll-mt-6">
					<div class="flex flex-wrap items-start justify-between gap-3">
						<div>
							<p class="text-[11px] font-bold uppercase tracking-[0.08em] inline-flex items-center gap-1.5" style="color: var(--accent-text);">
								<History class="h-3.5 w-3.5" />
								Arsip Log · Multi-Preview Klien
							</p>
							<h2 class="text-lg font-extrabold" style="color: var(--ink-primary);">
								Log Revisi &amp; Riwayat Preview Klien ({orderRevisions.length})
							</h2>
							<p class="text-xs mt-1" style="color: var(--ink-muted);">
								Catatan mentah, file <code>.docx</code>, preview halaman, dan hasil QA dari putaran sebelumnya disimpan di sini sebagai log. Panel atas dan sidebar kanan selalu memakai <strong>Source of Truth terbaru</strong>.
							</p>
						</div>
					</div>

					{#if orderRevisions.length === 0}
						<div class="rounded-xl border p-5 text-center text-xs" style="border-color: var(--border-hairline); background-color: var(--bg-elevated); color: var(--ink-muted);">
							Belum ada arsip revisi. Log otomatis tercatat setiap kali QA selesai, file <code>.docx</code> diganti, catatan diperbarui setelah build, atau state dikembalikan.
						</div>
					{:else}
						<div class="space-y-3">
							{#each orderRevisions as rev (rev.id)}
								<article class="rounded-xl border overflow-hidden" style="border-color: var(--border-hairline); background-color: var(--bg-elevated);">
									<div class="p-3.5 flex flex-wrap items-center justify-between gap-2.5">
										<div class="flex flex-wrap items-center gap-2 min-w-0">
											<span class="font-mono text-xs font-extrabold px-2 py-0.5 rounded-md bg-[#0F172A] text-[#FEF08A]">
												Rev #{rev.revision_number}
											</span>
											<span class="text-xs font-extrabold" style="color: var(--ink-primary);">
												{revisionTriggerLabel(rev.trigger_event)}
											</span>
											<span class="rounded-full px-2 py-0.5 text-[10px] font-bold" style="background-color: var(--bg-subtle); color: var(--ink-secondary);">
												{ORDER_STATUS_META[rev.status_at_snapshot]?.shortLabel ?? rev.status_at_snapshot}
											</span>
											{#if rev.qa_report}
												<span class="rounded-full px-2 py-0.5 text-[10px] font-extrabold tabular-nums bg-emerald-500/15 text-emerald-700 dark:text-emerald-300">
													QA {rev.qa_report.score}/100
												</span>
											{/if}
											<span class="text-[11px]" style="color: var(--ink-muted);">
												· {formatShortDate(rev.created_at)}
											</span>
										</div>

										<div class="flex items-center gap-1.5 shrink-0">
											{#if rev.generated_docx_filename}
												<button
													type="button"
													disabled={busyAction === `dl-rev-${rev.id}`}
													onclick={() => handleDownloadRevisionDocx(rev)}
													class="btn-ghost text-[11px] py-1 px-2.5"
												>
													<Download class="h-3 w-3" />
													{busyAction === `dl-rev-${rev.id}` ? 'Unduh...' : `Unduh v${rev.revision_number}`}
												</button>
											{/if}
											<button
												type="button"
												onclick={() => toggleRevisionExpand(rev.id)}
												class="btn-ghost text-[11px] py-1 px-2.5"
											>
												{#if expandedRevs[rev.id]}
													<ChevronUp class="h-3.5 w-3.5" />
													Tutup
												{:else}
													<ChevronDown class="h-3.5 w-3.5" />
													Detail
												{/if}
											</button>
										</div>
									</div>

									{#if expandedRevs[rev.id]}
										<div class="border-t p-4 space-y-3 text-xs" style="border-color: var(--border-hairline); background-color: var(--bg-surface);">
											<div class="flex flex-wrap items-center justify-between gap-2 text-[11px]" style="color: var(--ink-muted);">
												<span>Dicatat oleh: <strong style="color: var(--ink-secondary);">{rev.created_by}</strong></span>
												{#if rev.note}
													<span class="italic" style="color: var(--ink-secondary);">"{rev.note}"</span>
												{/if}
											</div>

											<!-- Archived raw notes -->
											<div class="rounded-lg border p-3 space-y-1.5" style="border-color: var(--border-hairline); background-color: var(--bg-elevated);">
												<div class="flex flex-wrap items-center justify-between gap-2">
													<p class="text-[10px] font-bold uppercase tracking-[0.06em]" style="color: var(--ink-muted);">
														Snapshot Catatan Mentah
													</p>
													<span class="rounded px-1.5 py-0.5 text-[9.5px] font-bold bg-[#FEF08A] text-[#0F172A]">
														Arsip Log · Bukan Source of Truth
													</span>
												</div>
												<p class="whitespace-pre-wrap leading-relaxed max-h-40 overflow-y-auto" style="color: var(--ink-secondary);">
													{rev.raw_notes_snapshot || '(Catatan mentah kosong pada revisi ini)'}
												</p>
											</div>

											{#if rev.guideline_text_snapshot}
												<div class="rounded-lg border p-3 space-y-1" style="border-color: var(--border-hairline); background-color: var(--bg-elevated);">
													<p class="text-[10px] font-bold uppercase tracking-[0.06em]" style="color: var(--ink-muted);">
														Snapshot Panduan Format
													</p>
													<p class="whitespace-pre-wrap leading-relaxed max-h-28 overflow-y-auto" style="color: var(--ink-secondary);">
														{rev.guideline_text_snapshot}
													</p>
												</div>
											{/if}

											{#if (rev.client_files ?? []).length > 0}
												<div class="space-y-1.5">
													<p class="text-[10px] font-bold uppercase tracking-[0.06em]" style="color: var(--ink-muted);">
														Lampiran Klien Saat Revisi ({(rev.client_files ?? []).length})
													</p>
													<div class="flex flex-wrap gap-1.5">
														{#each rev.client_files ?? [] as cf (`${rev.id}-${cf.id}`)}
															<span class="rounded-lg border px-2 py-1 text-[11px] inline-flex items-center gap-1.5" style="border-color: var(--border-hairline); background-color: var(--bg-elevated); color: var(--ink-primary);">
																<span class="font-mono text-[9.5px] uppercase" style="color: var(--accent-text);">{cf.file_kind}</span>
																<span class="font-semibold">{cf.filename}</span>
															</span>
														{/each}
													</div>
												</div>
											{/if}

											{#if (rev.qa_preview_files ?? []).length > 0}
												<div class="space-y-1.5">
													<p class="text-[10px] font-bold uppercase tracking-[0.06em]" style="color: var(--ink-muted);">
														Preview Halaman QA Arsip ({(rev.qa_preview_files ?? []).length} hal)
													</p>
													<div class="sidebar-scroll flex gap-2.5 overflow-x-auto pb-1.5">
														{#each rev.qa_preview_files ?? [] as pf, idx (`${rev.id}-pv-${idx}`)}
															<a
																href={pf.url}
																target="_blank"
																rel="noopener noreferrer"
																class="shrink-0 rounded-lg border overflow-hidden hover:border-[#2563EB] transition-colors bg-white"
																style="border-color: var(--border-hairline);"
																title={`Buka arsip ${pf.filename}`}
															>
																<img src={pf.url} alt={`Arsip Rev #${rev.revision_number} hal ${idx + 1}`} class="h-28 w-auto object-contain block" loading="lazy" />
																<span class="block text-center text-[9.5px] font-bold py-0.5" style="color: var(--ink-secondary); background-color: var(--bg-subtle);">
																	Hal {idx + 1}
																</span>
															</a>
														{/each}
													</div>
												</div>
											{/if}

											{#if rev.qa_report}
												<div class="rounded-lg border p-3 space-y-1" style="border-color: var(--border-hairline); background-color: var(--bg-elevated);">
													<p class="text-[10px] font-bold uppercase tracking-[0.06em]" style="color: var(--ink-muted);">
														Ringkasan QA Rev #{rev.revision_number}
													</p>
													<p style="color: var(--ink-primary);">{rev.qa_report.summary}</p>
												</div>
											{/if}
										</div>
									{/if}
								</article>
							{/each}
						</div>
					{/if}
				</section>

				<!-- PANEL 4: Completion & Handoff to Researcher -->
				<section class="paper-card p-5 sm:p-6 space-y-4">
					<div>
						<p class="text-[11px] font-bold uppercase tracking-[0.08em]" style="color: var(--accent-text);">
							Serah Terima ke Researcher
						</p>
						<h2 class="text-lg font-extrabold" style="color: var(--ink-primary);">
							Order ACC → Setor ke Researcher (Anonim)
						</h2>
						<p class="text-xs mt-1" style="color: var(--ink-muted);">
							Setelah klien ACC, semua data pribadi (nama, WA, email, NIM/NIS, sekolah/kampus, instansi) otomatis dihapus sebelum dikirim ke meja <strong>Researcher</strong> sebagai studi kasus anonim.
						</p>
					</div>

					<div class="flex flex-wrap items-center gap-3">
						{#if order.status === 'ready_to_send'}
							<button
								type="button"
								disabled={busyAction !== null}
								onclick={() =>
									runAction(
										'complete',
										() => api.updateOrder(order!.id, { status: 'completed_acc' }),
										'Order ditandai Selesai (ACC)! Siap diserahkan ke Researcher.'
									)}
								class="btn-cobalt"
							>
								<CheckCircle2 class="h-4 w-4" />
								Tandai Selesai (ACC)
							</button>
						{/if}

						{#if order.status === 'completed_acc'}
							{#if order.flywheel_idea_id}
								<a href="/research" class="btn-cobalt">
									<ShieldCheck class="h-4 w-4" />
									Sudah Terkirim · Lihat Meja Researcher
								</a>
							{:else}
								<button
									type="button"
									disabled={busyAction !== null}
									onclick={handleFlywheel}
									class="btn-cobalt"
								>
									<ShieldAlert class="h-4 w-4" />
									{busyAction === 'flywheel' ? 'Membersihkan data pribadi...' : 'Kirim ke Researcher (Studi Kasus Anonim)'}
								</button>
							{/if}
						{:else if order.status !== 'ready_to_send'}
							<p class="text-xs rounded-lg border px-3 py-2" style="border-color: var(--border-hairline); color: var(--ink-muted);">
								Selesaikan audit QA &amp; tandai <strong>Selesai (ACC)</strong> untuk meneruskan kasus anonim ke Researcher.
							</p>
						{/if}
					</div>
				</section>
			</div>

			<!-- Right Sidebar: Executive Client File Manager, Editable Source of Truth, Enriched Activity Timeline -->
			<aside class="lg:col-span-4 space-y-5">
				<!-- Hidden file input used by Ganti button on client file rows -->
				<input
					type="file"
					class="hidden"
					bind:this={replaceInputEl}
					onchange={handleReplaceFileChange}
				/>

				<!-- 1A. Foto Dokumentasi -->
				<div class="paper-card p-5 space-y-3">
					<div class="flex flex-wrap items-center justify-between gap-2">
						<div class="flex flex-wrap items-center gap-1.5">
							<span class="h-6 w-6 rounded-lg inline-flex items-center justify-center bg-emerald-500/15 text-emerald-700 dark:text-emerald-300 shrink-0">
								<ImageIcon class="h-3.5 w-3.5" />
							</span>
							<h3 class="text-[11px] font-bold uppercase tracking-[0.08em]" style="color: var(--ink-primary);">
								Foto Dokumentasi ({photoFiles.length}/{ORDER_FILE_LIMITS.photo})
							</h3>
							<span class="rounded bg-emerald-500/15 text-emerald-700 dark:text-emerald-300 px-1.5 py-0.5 text-[9px] font-extrabold uppercase tracking-[0.05em]">
								Dokumentasi
							</span>
						</div>
						<button
							type="button"
							disabled={busyAction !== null || (!showAddPhoto && photoFiles.length >= ORDER_FILE_LIMITS.photo)}
							onclick={() => (showAddPhoto = !showAddPhoto)}
							class="btn-ghost text-[11px] py-1 px-2"
						>
							{#if showAddPhoto}
								<X class="h-3 w-3" />
								Tutup
							{:else if photoFiles.length >= ORDER_FILE_LIMITS.photo}
								Penuh
							{:else}
								<Plus class="h-3 w-3" />
								Tambah Foto
							{/if}
						</button>
					</div>

					{#if showAddPhoto}
						<div class="rounded-xl border p-3 space-y-2.5 text-xs border-emerald-500/30 bg-emerald-500/5">
							<div class="flex flex-wrap items-center justify-between gap-2">
								<span class="text-[10px] font-bold uppercase tracking-[0.06em] text-emerald-700 dark:text-emerald-300">
									.png / .jpg / .webp / .jfif / .gif · sisa {remainingSlotsForKind('photo')}
								</span>
								<label class="btn-ghost text-[11px] py-1 px-2.5 {busyAction !== null || addPhotoSelected.length >= remainingSlotsForKind('photo') ? 'opacity-50 pointer-events-none' : 'cursor-pointer'}">
									<Plus class="h-3 w-3" />
									{addPhotoSelected.length >= remainingSlotsForKind('photo') ? 'Slot Penuh' : 'Pilih Foto'}
									<input
										type="file"
										multiple
										disabled={busyAction !== null || addPhotoSelected.length >= remainingSlotsForKind('photo')}
										accept={acceptForKind('photo')}
										onchange={(e) => handleDomainFilePick('photo', e)}
										class="hidden"
									/>
								</label>
							</div>
							{#if addPhotoSelected.length > 0}
								<div class="flex flex-wrap gap-1.5">
									{#each addPhotoSelected as pf, idx (`ph-${pf.name}-${pf.size}-${pf.lastModified}`)}
										<span class="inline-flex items-center gap-1 rounded-lg border px-2 py-0.5 text-[10.5px] font-semibold max-w-full" style="border-color: var(--border-hairline); background-color: var(--bg-surface); color: var(--ink-primary);">
											<span class="truncate max-w-[150px]">{pf.name}</span>
											<button type="button" disabled={busyAction !== null} onclick={() => removeDomainSelected('photo', idx)} class="hover:opacity-75 cursor-pointer disabled:opacity-40" style="color: var(--ink-muted);" aria-label="Hapus {pf.name}">
												<X class="h-3 w-3" />
											</button>
										</span>
									{/each}
								</div>
							{:else}
								<p class="text-[11px]" style="color: var(--ink-muted);">Bisa pilih beberapa kali sebelum upload (maks. {ORDER_FILE_LIMITS.photo} foto).</p>
							{/if}
							<div class="flex justify-end gap-1.5">
								<button type="button" disabled={busyAction !== null} onclick={() => { showAddPhoto = false; addPhotoSelected = []; }} class="btn-ghost text-[11px] py-1 px-2.5">
									Batal
								</button>
								<button
									type="button"
									disabled={busyAction !== null || addPhotoSelected.length === 0}
									onclick={() => handleAddDomainFiles('photo')}
									class="btn-cobalt text-[11px] py-1 px-3"
								>
									<Upload class="h-3 w-3" />
									{busyAction === 'add-photo' ? 'Mengunggah...' : `Upload (${addPhotoSelected.length})`}
								</button>
							</div>
						</div>
					{/if}

					{#if photoFiles.length === 0}
						<p class="text-xs" style="color: var(--ink-muted);">Belum ada foto dokumentasi. Klik <strong>+ Tambah Foto</strong> bila klien mengirim dokumentasi.</p>
					{:else}
						<div class="grid grid-cols-2 gap-2.5">
							{#each photoFiles as f (f.id)}
								<div class="rounded-xl border overflow-hidden flex flex-col justify-between text-xs" style="border-color: var(--border-hairline); background-color: var(--bg-elevated);">
									<a href={f.url} target="_blank" rel="noopener noreferrer" class="block bg-slate-100 dark:bg-slate-900 overflow-hidden" title="Buka {f.filename}">
										<img src={f.url} alt={f.filename} class="w-full h-24 object-cover block hover:scale-105 transition-transform" loading="lazy" />
									</a>
									<div class="p-2 space-y-1.5">
										<p class="font-bold text-[11px] truncate" style="color: var(--ink-primary);" title={f.filename}>{f.filename}</p>
										<p class="text-[10px]" style="color: var(--ink-muted);">{formatBytes(f.size_bytes)}</p>
										<div class="flex items-center justify-between gap-1 pt-1 border-t" style="border-color: var(--border-hairline);">
											{#if confirmDeleteFileId === f.id}
												<button type="button" disabled={busyAction !== null} onclick={() => (confirmDeleteFileId = null)} class="btn-ghost text-[10px] py-0.5 px-1.5">Batal</button>
												<button type="button" disabled={busyAction !== null} onclick={() => handleDeleteClientFile(f.id, f.filename)} class="btn-danger text-[10px] py-0.5 px-1.5">
													{busyAction === `del-file-${f.id}` ? '...' : 'Hapus'}
												</button>
											{:else}
												<button type="button" disabled={busyAction !== null} onclick={() => triggerReplaceFile(f.id, f.file_kind)} class="btn-ghost text-[10px] py-0.5 px-1.5">
													<RefreshCw class="h-2.5 w-2.5 {busyAction === `replace-${f.id}` ? 'animate-spin' : ''}" />
													Ganti
												</button>
												<button type="button" disabled={busyAction !== null} onclick={() => (confirmDeleteFileId = f.id)} class="btn-ghost text-[10px] py-0.5 px-1.5" style="color: var(--danger); border-color: var(--danger-border);" aria-label="Hapus {f.filename}">
													<Trash2 class="h-2.5 w-2.5" />
												</button>
											{/if}
										</div>
									</div>
								</div>
							{/each}
						</div>
					{/if}
				</div>

				<!-- 1B. Scan Dokumen · PDF / Gambar Hasil Scan -->
				<div class="paper-card p-5 space-y-3">
					<div class="flex flex-wrap items-center justify-between gap-2">
						<div class="flex flex-wrap items-center gap-1.5">
							<span class="h-6 w-6 rounded-lg inline-flex items-center justify-center bg-violet-500/15 text-violet-700 dark:text-violet-300 shrink-0">
								<FileScan class="h-3.5 w-3.5" />
							</span>
							<h3 class="text-[11px] font-bold uppercase tracking-[0.08em]" style="color: var(--ink-primary);">
								Scan Dokumen ({scannedDocFiles.length}/{ORDER_FILE_LIMITS.scanned_doc})
							</h3>
							<span class="rounded bg-violet-500/15 text-violet-700 dark:text-violet-300 px-1.5 py-0.5 text-[9px] font-extrabold uppercase tracking-[0.05em]">
								Hasil Scan
							</span>
						</div>
						<button
							type="button"
							disabled={busyAction !== null || (!showAddScan && scannedDocFiles.length >= ORDER_FILE_LIMITS.scanned_doc)}
							onclick={() => (showAddScan = !showAddScan)}
							class="btn-ghost text-[11px] py-1 px-2"
						>
							{#if showAddScan}
								<X class="h-3 w-3" />
								Tutup
							{:else if scannedDocFiles.length >= ORDER_FILE_LIMITS.scanned_doc}
								Penuh
							{:else}
								<Plus class="h-3 w-3" />
								Tambah
							{/if}
						</button>
					</div>

					{#if showAddScan}
						<div class="rounded-xl border p-3 space-y-2.5 text-xs border-violet-500/35 bg-violet-500/5">
							<div class="flex flex-wrap items-center justify-between gap-2">
								<span class="text-[10px] font-bold uppercase tracking-[0.06em] text-violet-700 dark:text-violet-300">
									.pdf / gambar hasil scan · sisa {remainingSlotsForKind('scanned_doc')}
								</span>
								<label class="btn-ghost text-[11px] py-1 px-2.5 {busyAction !== null || addScanSelected.length >= remainingSlotsForKind('scanned_doc') ? 'opacity-50 pointer-events-none' : 'cursor-pointer'}">
									<Plus class="h-3 w-3" />
									{addScanSelected.length >= remainingSlotsForKind('scanned_doc') ? 'Slot Penuh' : 'Pilih Scan'}
									<input
										type="file"
										multiple
										disabled={busyAction !== null || addScanSelected.length >= remainingSlotsForKind('scanned_doc')}
										accept={acceptForKind('scanned_doc')}
										onchange={(e) => handleDomainFilePick('scanned_doc', e)}
										class="hidden"
									/>
								</label>
							</div>
							{#if addScanSelected.length > 0}
								<div class="flex flex-wrap gap-1.5">
									{#each addScanSelected as sf, idx (`sc-${sf.name}-${sf.size}-${sf.lastModified}`)}
										<span class="inline-flex items-center gap-1 rounded-lg border px-2 py-0.5 text-[10.5px] font-semibold max-w-full" style="border-color: var(--border-hairline); background-color: var(--bg-surface); color: var(--ink-primary);">
											<span class="truncate max-w-[150px]">{sf.name}</span>
											<button type="button" disabled={busyAction !== null} onclick={() => removeDomainSelected('scanned_doc', idx)} class="hover:opacity-75 cursor-pointer disabled:opacity-40" style="color: var(--ink-muted);" aria-label="Hapus {sf.name}">
												<X class="h-3 w-3" />
											</button>
										</span>
									{/each}
								</div>
							{:else}
								<p class="text-[11px]" style="color: var(--ink-muted);">Upload PDF atau foto hasil scan dokumen (maks. {ORDER_FILE_LIMITS.scanned_doc} file).</p>
							{/if}
							<div class="flex justify-end gap-1.5">
								<button type="button" disabled={busyAction !== null} onclick={() => { showAddScan = false; addScanSelected = []; }} class="btn-ghost text-[11px] py-1 px-2.5">
									Batal
								</button>
								<button
									type="button"
									disabled={busyAction !== null || addScanSelected.length === 0}
									onclick={() => handleAddDomainFiles('scanned_doc')}
									class="btn-cobalt text-[11px] py-1 px-3"
								>
									<Upload class="h-3 w-3" />
									{busyAction === 'add-scanned_doc' ? 'Mengunggah...' : `Upload (${addScanSelected.length})`}
								</button>
							</div>
						</div>
					{/if}

					{#if scannedDocFiles.length === 0}
						<p class="text-xs" style="color: var(--ink-muted);">Belum ada file scan dokumen (lembar pengesahan, surat tugas, daftar hadir, dll).</p>
					{:else}
						<div class="space-y-2">
							{#each scannedDocFiles as f (f.id)}
								<div class="rounded-xl border p-2.5 space-y-2 text-xs" style="border-color: var(--border-hairline); background-color: var(--bg-elevated);">
									{#if f.mime_type.startsWith('image/')}
										<a href={f.url} target="_blank" rel="noopener noreferrer" class="flex items-center gap-2.5 hover:opacity-85 transition-opacity" title="Buka {f.filename}">
											<img src={f.url} alt={f.filename} class="w-12 h-12 rounded-lg object-cover shrink-0 bg-slate-100 dark:bg-slate-900 border" style="border-color: var(--border-hairline);" loading="lazy" />
											<div class="min-w-0 flex-1">
												<p class="font-bold truncate" style="color: var(--ink-primary);" title={f.filename}>{f.filename}</p>
												<div class="flex items-center gap-1.5 mt-0.5">
													<span class="text-[11px]" style="color: var(--ink-muted);">{formatBytes(f.size_bytes)}</span>
													<span class="uppercase font-mono text-[9.5px] shrink-0 px-1.5 py-0.5 rounded bg-violet-500/15 text-violet-700 dark:text-violet-300">
														{fileKindLabel(f.file_kind)}
													</span>
												</div>
											</div>
										</a>
									{:else}
										<a href={f.url} target="_blank" rel="noopener noreferrer" class="block hover:opacity-80 transition-opacity">
											<div class="flex items-center justify-between gap-2">
												<span class="font-bold truncate" style="color: var(--ink-primary);" title={f.filename}>{f.filename}</span>
												<span class="uppercase font-mono text-[9.5px] shrink-0 px-1.5 py-0.5 rounded bg-violet-500/15 text-violet-700 dark:text-violet-300">
													{fileKindLabel(f.file_kind)}
												</span>
											</div>
											<p class="text-[11px] mt-0.5" style="color: var(--ink-muted);">{formatBytes(f.size_bytes)}</p>
										</a>
									{/if}
									<div class="flex items-center justify-end gap-1.5 pt-1 border-t" style="border-color: var(--border-hairline);">
										{#if confirmDeleteFileId === f.id}
											<span class="text-[10.5px] font-bold mr-auto" style="color: var(--danger);">Hapus file?</span>
											<button type="button" disabled={busyAction !== null} onclick={() => (confirmDeleteFileId = null)} class="btn-ghost text-[10.5px] py-0.5 px-2">Batal</button>
											<button type="button" disabled={busyAction !== null} onclick={() => handleDeleteClientFile(f.id, f.filename)} class="btn-danger text-[10.5px] py-0.5 px-2">
												{busyAction === `del-file-${f.id}` ? 'Hapus...' : 'Ya'}
											</button>
										{:else}
											<button type="button" disabled={busyAction !== null} onclick={() => triggerReplaceFile(f.id, f.file_kind)} class="btn-ghost text-[10.5px] py-0.5 px-2">
												<RefreshCw class="h-3 w-3 {busyAction === `replace-${f.id}` ? 'animate-spin' : ''}" />
												{busyAction === `replace-${f.id}` ? 'Ganti...' : 'Ganti'}
											</button>
											<button type="button" disabled={busyAction !== null} onclick={() => (confirmDeleteFileId = f.id)} class="btn-ghost text-[10.5px] py-0.5 px-2" style="color: var(--danger); border-color: var(--danger-border);">
												<Trash2 class="h-3 w-3" />
												Hapus
											</button>
										{/if}
									</div>
								</div>
							{/each}
						</div>
					{/if}
				</div>

				<!-- 1C. Dokumen Mentah · Bahan Teks / Word -->
				<div class="paper-card p-5 space-y-3">
					<div class="flex flex-wrap items-center justify-between gap-2">
						<div class="flex flex-wrap items-center gap-1.5">
							<span class="h-6 w-6 rounded-lg inline-flex items-center justify-center bg-[#2563EB]/12 text-[#2563EB] shrink-0">
								<FileText class="h-3.5 w-3.5" />
							</span>
							<h3 class="text-[11px] font-bold uppercase tracking-[0.08em]" style="color: var(--ink-primary);">
								Dokumen Mentah ({rawDocxFiles.length}/{ORDER_FILE_LIMITS.raw_docx})
							</h3>
							<span class="rounded bg-[#2563EB]/12 text-[#2563EB] px-1.5 py-0.5 text-[9px] font-extrabold uppercase tracking-[0.05em]">
								Bahan Teks
							</span>
						</div>
						<button
							type="button"
							disabled={busyAction !== null || (!showAddDocx && rawDocxFiles.length >= ORDER_FILE_LIMITS.raw_docx)}
							onclick={() => (showAddDocx = !showAddDocx)}
							class="btn-ghost text-[11px] py-1 px-2"
						>
							{#if showAddDocx}
								<X class="h-3 w-3" />
								Tutup
							{:else if rawDocxFiles.length >= ORDER_FILE_LIMITS.raw_docx}
								Penuh
							{:else}
								<Plus class="h-3 w-3" />
								Tambah
							{/if}
						</button>
					</div>

					{#if showAddDocx}
						<div class="rounded-xl border p-3 space-y-2.5 text-xs" style="border-color: var(--accent-soft-border); background-color: var(--accent-soft);">
							<div class="flex flex-wrap items-center justify-between gap-2">
								<span class="text-[10px] font-bold uppercase tracking-[0.06em]" style="color: var(--accent-text);">
									.docx / .txt / .md · sisa {remainingSlotsForKind('raw_docx')}
								</span>
								<label class="btn-ghost text-[11px] py-1 px-2.5 {busyAction !== null || addDocxSelected.length >= remainingSlotsForKind('raw_docx') ? 'opacity-50 pointer-events-none' : 'cursor-pointer'}">
									<Plus class="h-3 w-3" />
									{addDocxSelected.length >= remainingSlotsForKind('raw_docx') ? 'Slot Penuh' : 'Pilih File'}
									<input
										type="file"
										multiple
										disabled={busyAction !== null || addDocxSelected.length >= remainingSlotsForKind('raw_docx')}
										accept={acceptForKind('raw_docx')}
										onchange={(e) => handleDomainFilePick('raw_docx', e)}
										class="hidden"
									/>
								</label>
							</div>
							{#if addDocxSelected.length > 0}
								<div class="flex flex-wrap gap-1.5">
									{#each addDocxSelected as df, idx (`dx-${df.name}-${df.size}-${df.lastModified}`)}
										<span class="inline-flex items-center gap-1 rounded-lg border px-2 py-0.5 text-[10.5px] font-semibold max-w-full" style="border-color: var(--border-hairline); background-color: var(--bg-surface); color: var(--ink-primary);">
											<span class="truncate max-w-[150px]">{df.name}</span>
											<button type="button" disabled={busyAction !== null} onclick={() => removeDomainSelected('raw_docx', idx)} class="hover:opacity-75 cursor-pointer disabled:opacity-40" style="color: var(--ink-muted);" aria-label="Hapus {df.name}">
												<X class="h-3 w-3" />
											</button>
										</span>
									{/each}
								</div>
							{/if}
							<div class="flex justify-end gap-1.5">
								<button type="button" disabled={busyAction !== null} onclick={() => { showAddDocx = false; addDocxSelected = []; }} class="btn-ghost text-[11px] py-1 px-2.5">
									Batal
								</button>
								<button
									type="button"
									disabled={busyAction !== null || addDocxSelected.length === 0}
									onclick={() => handleAddDomainFiles('raw_docx')}
									class="btn-cobalt text-[11px] py-1 px-3"
								>
									<Upload class="h-3 w-3" />
									{busyAction === 'add-raw_docx' ? 'Mengunggah...' : `Upload (${addDocxSelected.length})`}
								</button>
							</div>
						</div>
					{/if}

					{#if rawDocxFiles.length === 0}
						<p class="text-xs" style="color: var(--ink-muted);">Belum ada file <code>.docx</code>/teks mentah dari klien.</p>
					{:else}
						<div class="space-y-2">
							{#each rawDocxFiles as f (f.id)}
								<div class="rounded-xl border p-2.5 space-y-2 text-xs" style="border-color: var(--border-hairline); background-color: var(--bg-elevated);">
									<a href={f.url} target="_blank" rel="noopener noreferrer" class="block hover:opacity-80 transition-opacity">
										<div class="flex items-center justify-between gap-2">
											<span class="font-bold truncate" style="color: var(--ink-primary);" title={f.filename}>{f.filename}</span>
											<span class="uppercase font-mono text-[9.5px] shrink-0 px-1.5 py-0.5 rounded" style="background-color: var(--accent-soft); color: var(--accent-text);">
												{fileKindLabel(f.file_kind)}
											</span>
										</div>
										<p class="text-[11px] mt-0.5" style="color: var(--ink-muted);">{formatBytes(f.size_bytes)}</p>
									</a>
									<div class="flex items-center justify-end gap-1.5 pt-1 border-t" style="border-color: var(--border-hairline);">
										{#if confirmDeleteFileId === f.id}
											<span class="text-[10.5px] font-bold mr-auto" style="color: var(--danger);">Hapus file?</span>
											<button type="button" disabled={busyAction !== null} onclick={() => (confirmDeleteFileId = null)} class="btn-ghost text-[10.5px] py-0.5 px-2">Batal</button>
											<button type="button" disabled={busyAction !== null} onclick={() => handleDeleteClientFile(f.id, f.filename)} class="btn-danger text-[10.5px] py-0.5 px-2">
												{busyAction === `del-file-${f.id}` ? 'Hapus...' : 'Ya'}
											</button>
										{:else}
											<button type="button" disabled={busyAction !== null} onclick={() => triggerReplaceFile(f.id, f.file_kind)} class="btn-ghost text-[10.5px] py-0.5 px-2">
												<RefreshCw class="h-3 w-3 {busyAction === `replace-${f.id}` ? 'animate-spin' : ''}" />
												{busyAction === `replace-${f.id}` ? 'Ganti...' : 'Ganti'}
											</button>
											<button type="button" disabled={busyAction !== null} onclick={() => (confirmDeleteFileId = f.id)} class="btn-ghost text-[10.5px] py-0.5 px-2" style="color: var(--danger); border-color: var(--danger-border);">
												<Trash2 class="h-3 w-3" />
												Hapus
											</button>
										{/if}
									</div>
								</div>
							{/each}
						</div>
					{/if}
				</div>

				<!-- 1D. Buku Panduan Format · Aturan Format -->
				<div class="paper-card p-5 space-y-3">
					<div class="flex flex-wrap items-center justify-between gap-2">
						<div class="flex flex-wrap items-center gap-1.5">
							<span class="h-6 w-6 rounded-lg inline-flex items-center justify-center bg-amber-500/15 text-amber-700 dark:text-amber-300 shrink-0">
								<BookOpen class="h-3.5 w-3.5" />
							</span>
							<h3 class="text-[11px] font-bold uppercase tracking-[0.08em]" style="color: var(--ink-primary);">
								Buku Panduan ({guidelineFiles.length}/{ORDER_FILE_LIMITS.guideline})
							</h3>
							<span class="rounded bg-amber-500/15 text-amber-700 dark:text-amber-300 px-1.5 py-0.5 text-[9px] font-extrabold uppercase tracking-[0.05em]">
								Aturan Format
							</span>
						</div>
						<button
							type="button"
							disabled={busyAction !== null || (!showAddGuideline && guidelineFiles.length >= ORDER_FILE_LIMITS.guideline)}
							onclick={() => (showAddGuideline = !showAddGuideline)}
							class="btn-ghost text-[11px] py-1 px-2"
						>
							{#if showAddGuideline}
								<X class="h-3 w-3" />
								Tutup
							{:else if guidelineFiles.length >= ORDER_FILE_LIMITS.guideline}
								Penuh
							{:else}
								<Plus class="h-3 w-3" />
								Tambah
							{/if}
						</button>
					</div>

					{#if showAddGuideline}
						<div class="rounded-xl border p-3 space-y-2.5 text-xs border-amber-500/35 bg-amber-500/5">
							<div class="flex flex-wrap items-center justify-between gap-2">
								<span class="text-[10px] font-bold uppercase tracking-[0.06em] text-amber-700 dark:text-amber-300">
									.pdf / .docx / .txt / gambar · sisa {remainingSlotsForKind('guideline')}
								</span>
								<label class="btn-ghost text-[11px] py-1 px-2.5 {busyAction !== null || addGuidelineSelected.length >= remainingSlotsForKind('guideline') ? 'opacity-50 pointer-events-none' : 'cursor-pointer'}">
									<Plus class="h-3 w-3" />
									{addGuidelineSelected.length >= remainingSlotsForKind('guideline') ? 'Slot Penuh' : 'Pilih Panduan'}
									<input
										type="file"
										multiple
										disabled={busyAction !== null || addGuidelineSelected.length >= remainingSlotsForKind('guideline')}
										accept={acceptForKind('guideline')}
										onchange={(e) => handleDomainFilePick('guideline', e)}
										class="hidden"
									/>
								</label>
							</div>
							{#if addGuidelineSelected.length > 0}
								<div class="flex flex-wrap gap-1.5">
									{#each addGuidelineSelected as gf, idx (`gd-${gf.name}-${gf.size}-${gf.lastModified}`)}
										<span class="inline-flex items-center gap-1 rounded-lg border px-2 py-0.5 text-[10.5px] font-semibold max-w-full" style="border-color: var(--border-hairline); background-color: var(--bg-surface); color: var(--ink-primary);">
											<span class="truncate max-w-[150px]">{gf.name}</span>
											<button type="button" disabled={busyAction !== null} onclick={() => removeDomainSelected('guideline', idx)} class="hover:opacity-75 cursor-pointer disabled:opacity-40" style="color: var(--ink-muted);" aria-label="Hapus {gf.name}">
												<X class="h-3 w-3" />
											</button>
										</span>
									{/each}
								</div>
							{/if}
							<div class="flex justify-end gap-1.5">
								<button type="button" disabled={busyAction !== null} onclick={() => { showAddGuideline = false; addGuidelineSelected = []; }} class="btn-ghost text-[11px] py-1 px-2.5">
									Batal
								</button>
								<button
									type="button"
									disabled={busyAction !== null || addGuidelineSelected.length === 0}
									onclick={() => handleAddDomainFiles('guideline')}
									class="btn-cobalt text-[11px] py-1 px-3"
								>
									<Upload class="h-3 w-3" />
									{busyAction === 'add-guideline' ? 'Mengunggah...' : `Upload (${addGuidelineSelected.length})`}
								</button>
							</div>
						</div>
					{/if}

					{#if guidelineFiles.length === 0}
						<p class="text-xs" style="color: var(--ink-muted);">Belum ada file buku panduan kampus/sekolah.</p>
					{:else}
						<div class="space-y-2">
							{#each guidelineFiles as f (f.id)}
								<div class="rounded-xl border p-2.5 space-y-2 text-xs" style="border-color: var(--border-hairline); background-color: var(--bg-elevated);">
									<a href={f.url} target="_blank" rel="noopener noreferrer" class="block hover:opacity-80 transition-opacity">
										<div class="flex items-center justify-between gap-2">
											<span class="font-bold truncate" style="color: var(--ink-primary);" title={f.filename}>{f.filename}</span>
											<span class="uppercase font-mono text-[9.5px] shrink-0 px-1.5 py-0.5 rounded bg-amber-500/15 text-amber-700 dark:text-amber-300">
												{fileKindLabel(f.file_kind)}
											</span>
										</div>
										<p class="text-[11px] mt-0.5" style="color: var(--ink-muted);">{formatBytes(f.size_bytes)}</p>
									</a>
									<div class="flex items-center justify-end gap-1.5 pt-1 border-t" style="border-color: var(--border-hairline);">
										{#if confirmDeleteFileId === f.id}
											<span class="text-[10.5px] font-bold mr-auto" style="color: var(--danger);">Hapus file?</span>
											<button type="button" disabled={busyAction !== null} onclick={() => (confirmDeleteFileId = null)} class="btn-ghost text-[10.5px] py-0.5 px-2">Batal</button>
											<button type="button" disabled={busyAction !== null} onclick={() => handleDeleteClientFile(f.id, f.filename)} class="btn-danger text-[10.5px] py-0.5 px-2">
												{busyAction === `del-file-${f.id}` ? 'Hapus...' : 'Ya'}
											</button>
										{:else}
											<button type="button" disabled={busyAction !== null} onclick={() => triggerReplaceFile(f.id, f.file_kind)} class="btn-ghost text-[10.5px] py-0.5 px-2">
												<RefreshCw class="h-3 w-3 {busyAction === `replace-${f.id}` ? 'animate-spin' : ''}" />
												{busyAction === `replace-${f.id}` ? 'Ganti...' : 'Ganti'}
											</button>
											<button type="button" disabled={busyAction !== null} onclick={() => (confirmDeleteFileId = f.id)} class="btn-ghost text-[10.5px] py-0.5 px-2" style="color: var(--danger); border-color: var(--danger-border);">
												<Trash2 class="h-3 w-3" />
												Hapus
											</button>
										{/if}
									</div>
								</div>
							{/each}
						</div>
					{/if}
				</div>

				<!-- 1b. Divisi Scout · Data Perusahaan / Instansi -->
				<div id="scout-intel" class="paper-card p-5 space-y-3 scroll-mt-6">
					<div class="flex flex-wrap items-center justify-between gap-2">
						<div class="flex items-center gap-2 min-w-0">
							<DivisionIcon division="scout" size="sm" badge />
							<div class="min-w-0">
								<h3 class="text-[11px] font-bold uppercase tracking-[0.08em] truncate" style="color: var(--ink-muted);">
									Divisi Scout ({orderScoutRequests.length})
								</h3>
								<p class="text-[10.5px] truncate" style="color: var(--ink-faint);">
									Scrape &amp; riset profil perusahaan klien
								</p>
							</div>
						</div>
						<button type="button" onclick={openScoutModal} class="btn-ghost text-[11px] py-1 px-2">
							<Plus class="h-3 w-3" />
							Minta Cari
						</button>
					</div>

					{#if orderScoutRequests.length === 0}
						<p class="text-xs rounded-xl border border-dashed p-3" style="border-color: var(--border-strong); color: var(--ink-faint);">
							Belum ada request ke Divisi Scout untuk order ini. Klik <strong>Minta Cari</strong> bila profil, alamat, atau visi-misi instansi belum lengkap.
						</p>
					{:else}
						<div class="space-y-2.5">
							{#each orderScoutRequests as req (req.id)}
								<div class="rounded-xl border p-3 space-y-2" style="border-color: var(--border-hairline); background-color: var(--bg-subtle);">
									<div class="flex items-start justify-between gap-2">
										<div class="min-w-0">
											<p class="text-xs font-extrabold truncate" style="color: var(--ink-primary);">
												{req.company_name}
											</p>
											{#if req.location_hint}
												<p class="text-[10.5px] truncate" style="color: var(--ink-muted);">
													{req.location_hint}
												</p>
											{/if}
										</div>
										<span
											class="shrink-0 rounded-full border px-2 py-0.5 text-[10px] font-bold uppercase tracking-[0.04em]"
											style="background-color: {(SCOUT_STATUS_META[req.status] ?? SCOUT_STATUS_META.pending).bg}; color: {(SCOUT_STATUS_META[req.status] ?? SCOUT_STATUS_META.pending).text}; border-color: {(SCOUT_STATUS_META[req.status] ?? SCOUT_STATUS_META.pending).border};"
										>
											{(SCOUT_STATUS_META[req.status] ?? SCOUT_STATUS_META.pending).label}
										</span>
									</div>

									{#if req.last_error && req.status === 'failed'}
										<p class="text-[11px] rounded-lg px-2 py-1.5" style="background-color: var(--danger-soft); color: var(--danger);">
											{req.last_error}
										</p>
									{/if}

									{#if req.result_profile}
										<div class="space-y-1 text-[11px] rounded-lg border p-2.5" style="border-color: var(--border-hairline); background-color: var(--bg-elevated); color: var(--ink-secondary);">
											{#if req.result_profile.industry}
												<p><strong style="color: var(--ink-primary);">Bidang:</strong> {req.result_profile.industry}</p>
											{/if}
											{#if req.result_profile.address}
												<p><strong style="color: var(--ink-primary);">Alamat:</strong> {req.result_profile.address}</p>
											{/if}
											{#if req.result_profile.overview}
												<p class="line-clamp-3">{req.result_profile.overview}</p>
											{/if}
											{#if req.result_profile.vision}
												<p class="line-clamp-2"><strong style="color: var(--ink-primary);">Visi:</strong> {req.result_profile.vision}</p>
											{/if}
											{#if req.result_profile.org_structure}
												<p class="line-clamp-2"><strong style="color: var(--ink-primary);">Struktur:</strong> {req.result_profile.org_structure}</p>
											{/if}
											{#if req.sources.length > 0}
												<a
													href={req.sources[0].url}
													target="_blank"
													rel="noopener noreferrer"
													class="inline-flex items-center gap-1 font-semibold underline pt-0.5"
													style="color: #0284C7;"
												>
													<ExternalLink class="h-3 w-3" />
													{req.sources[0].title || 'Lihat Sumber'}
												</a>
											{/if}
										</div>
									{/if}

									<div class="flex flex-wrap items-center justify-between gap-2 pt-0.5">
										<span class="text-[10px]" style="color: var(--ink-faint);">
											{formatRelativeTime(req.updated_at)}
											{#if req.applied_to_order_at}
												· <strong style="color: #059669;">Diterapkan</strong>
											{/if}
										</span>
										<div class="flex items-center gap-1.5">
											{#if req.status === 'pending' || req.status === 'failed'}
												<button
													type="button"
													onclick={() => handleRunOrderScout(req)}
													disabled={busyAction !== null}
													class="btn-cobalt text-[11px] py-1 px-2.5"
												>
													<Play class="h-3 w-3" />
													{busyAction === `scout-run-${req.id}` ? 'Scraping...' : 'Jalankan Scrape'}
												</button>
											{:else if req.status === 'completed'}
												<button
													type="button"
													onclick={() => handleApplyOrderScout(req)}
													disabled={busyAction !== null}
													class="btn-ghost text-[11px] py-1 px-2.5 font-bold"
													style="color: #059669; border-color: rgba(16, 185, 129, 0.35);"
												>
													{#if req.applied_to_order_at}
														<RefreshCw class="h-3 w-3" />
														{busyAction === `scout-apply-${req.id}` ? 'Menerapkan...' : 'Terapkan Ulang'}
													{:else}
														<CheckCircle2 class="h-3 w-3" />
														{busyAction === `scout-apply-${req.id}` ? 'Menerapkan...' : 'Terapkan ke Catatan'}
													{/if}
												</button>
											{/if}
										</div>
									</div>
								</div>
							{/each}
						</div>
					{/if}
				</div>

				<!-- 2. Catatan Mentah & Panduan · Editable Source of Truth -->
				<div id="source-of-truth" class="paper-card p-5 space-y-3 scroll-mt-6">
					<div class="flex flex-wrap items-center justify-between gap-2">
						<div class="flex flex-wrap items-center gap-1.5">
							<h3 class="text-[11px] font-bold uppercase tracking-[0.08em]" style="color: var(--ink-muted);">
								Catatan Mentah &amp; Panduan
							</h3>
							<span class="rounded bg-emerald-500/15 text-emerald-700 dark:text-emerald-300 px-1.5 py-0.5 text-[9px] font-extrabold uppercase tracking-[0.05em]">
								Source of Truth
							</span>
						</div>
						{#if !editingSource}
							<button type="button" onclick={startEditSource} class="btn-ghost text-[11px] py-1 px-2">
								<Pencil class="h-3 w-3" />
								Edit
							</button>
						{/if}
					</div>

					{#if editingSource}
						<div class="space-y-3 text-xs">
							{#if hasGeneratedArtifacts}
								<div class="rounded-lg border px-2.5 py-2 text-[11px] bg-[#FEF08A]/25 border-[#FDE047] dark:bg-[#FEF08A]/10 dark:border-[#FEF08A]/30" style="color: var(--ink-primary);">
									Versi catatan &amp; hasil <code>.docx</code>/QA sebelumnya akan otomatis diarsipkan ke <strong>Log Revisi</strong> saat disimpan.
								</div>
							{/if}

							<div class="space-y-1">
								<div class="flex items-center justify-between gap-2">
									<label for="edit-raw-notes" class="text-[10px] font-bold uppercase tracking-[0.06em]" style="color: var(--ink-muted);">
										Catatan Mentah / Logbook
									</label>
									<button
										type="button"
										onclick={() => (editRawNotes = '')}
										class="text-[10.5px] font-bold hover:underline cursor-pointer"
										style="color: var(--accent-text);"
									>
										Kosongkan &amp; Tulis Baru
									</button>
								</div>
								<textarea
									id="edit-raw-notes"
									rows="6"
									class="archival-input w-full text-xs leading-relaxed"
									bind:value={editRawNotes}
									placeholder="Tulis catatan mentah atau revisi terbaru klien..."
								></textarea>
							</div>

							<div class="space-y-1">
								<label for="edit-guideline-text" class="text-[10px] font-bold uppercase tracking-[0.06em]" style="color: var(--ink-muted);">
									Teks Panduan Format
								</label>
								<textarea
									id="edit-guideline-text"
									rows="4"
									class="archival-input w-full text-xs leading-relaxed"
									bind:value={editGuidelineText}
									placeholder="Aturan margin, font, spasi, bab wajib..."
								></textarea>
							</div>

							<div class="flex justify-end gap-1.5">
								<button type="button" onclick={() => (editingSource = false)} class="btn-ghost text-xs py-1.5 px-3">
									Batal
								</button>
								<button
									type="button"
									disabled={busyAction === 'save-source'}
									onclick={handleSaveSource}
									class="btn-cobalt text-xs py-1.5 px-3"
								>
									<Save class="h-3.5 w-3.5" />
									{busyAction === 'save-source' ? 'Menyimpan...' : 'Simpan'}
								</button>
							</div>
						</div>
					{:else}
						<div class="space-y-2.5">
							<p class="text-xs whitespace-pre-wrap leading-relaxed max-h-56 overflow-y-auto" style="color: var(--ink-secondary);">
								{order.raw_notes || 'Belum ada catatan mentah.'}
							</p>
							{#if order.guideline_text}
								<div class="pt-2 border-t space-y-1" style="border-color: var(--border-hairline);">
									<p class="text-[10px] font-bold uppercase tracking-[0.06em]" style="color: var(--ink-muted);">Panduan Aktif</p>
									<p class="text-[11px] whitespace-pre-wrap leading-relaxed max-h-32 overflow-y-auto" style="color: var(--ink-muted);">
										{order.guideline_text}
									</p>
								</div>
							{/if}
						</div>
					{/if}
				</div>

				<!-- 3. Enriched Activity Timeline -->
				<div class="paper-card p-5 space-y-3">
					<h3 class="text-[11px] font-bold uppercase tracking-[0.08em]" style="color: var(--ink-muted);">
						Aktivitas ({orderActivities.length})
					</h3>
					<div class="space-y-2.5 max-h-72 overflow-y-auto pr-1">
						{#each orderActivities as act (act.id)}
							<div class="text-xs border-l-2 pl-2.5 space-y-0.5" style="border-color: {act.action === 'status_reverted' ? '#D97706' : 'var(--accent-soft-border)'};">
								<p class="font-bold" style="color: var(--ink-primary);">{activityActionLabel(act.action)}</p>
								{#if activityDetailText(act)}
									<p class="text-[11px]" style="color: var(--ink-secondary);">{activityDetailText(act)}</p>
								{/if}
								<p class="text-[10.5px]" style="color: var(--ink-muted);">
									{act.actor_label} · {formatRelativeTime(act.created_at)}
								</p>
							</div>
						{/each}
					</div>
				</div>
			</aside>
		</div>
	{/if}
</div>

{#if showPriceModal && order}
	<div class="fixed inset-0 z-50 flex items-center justify-center p-4 bg-[#0F172A]/60 backdrop-blur-xs">
		<div class="paper-card w-full max-w-xl max-h-[90vh] overflow-y-auto p-6 space-y-4" role="dialog" aria-modal="true" aria-labelledby="price-modal-title">
			<div class="flex items-start justify-between gap-3">
				<div>
					<h2 id="price-modal-title" class="text-base font-extrabold" style="color: var(--ink-primary);">
						Tweak Harga — {order.order_code}
					</h2>
					<p class="text-xs mt-0.5" style="color: var(--ink-muted);">
						{order.client_name} · {order.report_type.toUpperCase()} · {order.package_type === 'paket_lengkap' ? 'Paket Lengkap' : 'Paket Rapi'}
					</p>
				</div>
				<button type="button" onclick={() => (showPriceModal = false)} class="btn-ghost p-1.5" aria-label="Tutup">
					<X class="h-4 w-4" />
				</button>
			</div>

			<form onsubmit={handleSavePriceTweak} class="space-y-4">
				<div class="grid grid-cols-1 sm:grid-cols-2 gap-3">
					<label class="block space-y-1">
						<span class="text-[11px] font-bold uppercase tracking-[0.06em]" style="color: var(--ink-muted);">Estimasi Halaman</span>
						<input type="number" min="1" max="500" class="archival-input w-full text-sm font-mono" bind:value={priceEstimatedPages} required />
					</label>
					<label class="block space-y-1">
						<span class="text-[11px] font-bold uppercase tracking-[0.06em]" style="color: var(--ink-muted);">Level Urgensi</span>
						<select class="archival-input w-full text-sm" bind:value={priceUrgencyLevel}>
							<option value="reguler">Reguler</option>
							<option value="prioritas">Prioritas</option>
							<option value="express">Express</option>
						</select>
					</label>
				</div>

				<!-- Quick Direct Total Override -->
				<div class="rounded-xl border p-3 flex flex-col sm:flex-row sm:items-end gap-2.5" style="border-color: var(--accent-soft-border); background-color: var(--accent-soft);">
					<label class="block flex-1 space-y-1">
						<span class="text-[11px] font-bold uppercase tracking-[0.06em]" style="color: var(--accent-text);">
							Atur Total Final Langsung (IDR)
						</span>
						<input type="number" min="0" step="1000" class="archival-input w-full font-mono text-sm" bind:value={priceDirectTotal} />
					</label>
					<button type="button" onclick={applyDirectTotalOverride} class="btn-cobalt text-xs py-2 px-3 shrink-0">
						Terapkan Selisih
					</button>
				</div>

				<!-- Breakdown Editor -->
				<div class="space-y-2">
					<div class="flex flex-wrap items-center justify-between gap-2">
						<span class="text-[11px] font-bold uppercase tracking-[0.06em]" style="color: var(--ink-muted);">
							Rincian Biaya ({priceBreakdown.length} baris)
						</span>
						<div class="flex items-center gap-1.5">
							<button type="button" onclick={() => addPriceRow('item')} class="btn-ghost text-[11px] py-1 px-2">
								<Plus class="h-3 w-3" />
								Tambah Item
							</button>
							<button type="button" onclick={() => addPriceRow('discount')} class="btn-ghost text-[11px] py-1 px-2">
								<Plus class="h-3 w-3" />
								Tambah Diskon
							</button>
						</div>
					</div>
					<div class="space-y-2">
						{#each priceBreakdown as row, idx (`price-row-${idx}`)}
							<div class="flex items-center gap-2">
								<input
									type="text"
									class="archival-input flex-1 text-xs py-1.5"
									placeholder="Label biaya / diskon..."
									bind:value={row.label}
									required
								/>
								<input
									type="number"
									step="1000"
									class="archival-input w-32 text-xs font-mono py-1.5 text-right"
									bind:value={row.amount_idr}
									required
								/>
								<button
									type="button"
									onclick={() => removePriceRow(idx)}
									class="btn-ghost p-1.5 shrink-0"
									aria-label="Hapus baris"
									disabled={priceBreakdown.length <= 1}
								>
									<Trash2 class="h-3.5 w-3.5" />
								</button>
							</div>
						{/each}
					</div>
					<div class="rounded-xl bg-[#0F172A] text-white px-4 py-3 flex items-center justify-between">
						<span class="text-xs font-bold uppercase tracking-[0.06em] text-[#93C5FD]">Total Final</span>
						<span class="text-lg font-mono font-extrabold text-[#FEF08A] tabular-nums">{formatIdr(priceTotalIdr)}</span>
					</div>
				</div>

				<label class="block space-y-1">
					<span class="text-[11px] font-bold uppercase tracking-[0.06em]" style="color: var(--ink-muted);">Catatan / Alasan Penyesuaian</span>
					<input
						type="text"
						class="archival-input w-full text-xs"
						bind:value={priceRationale}
						placeholder="Mis. Diskon promo mahasiswa / penyesuaian kompleksitas tabel."
					/>
				</label>

				<label class="flex items-start gap-2 text-xs cursor-pointer" style="color: var(--ink-secondary);">
					<input type="checkbox" class="mt-0.5" bind:checked={priceSyncWaDraft} />
					<span>Sinkronkan nominal baru ke <strong>Draft Balasan WA Awal</strong> (dan pending Inbox Permission quote jika masih menunggu ACC).</span>
				</label>

				<div class="flex justify-end gap-2 pt-1">
					<button type="button" onclick={() => (showPriceModal = false)} class="btn-ghost text-xs">Batal</button>
					<button type="submit" disabled={busyAction !== null} class="btn-cobalt text-xs">
						<Save class="h-3.5 w-3.5" />
						{busyAction === 'save-price' ? 'Menyimpan...' : 'Simpan Harga'}
					</button>
				</div>
			</form>
		</div>
	</div>
{/if}

{#if showScoutModal && order}
	<div class="fixed inset-0 z-50 flex items-center justify-center p-4 bg-[#0F172A]/60 backdrop-blur-xs">
		<div class="paper-card w-full max-w-lg p-6 space-y-4" role="dialog" aria-modal="true" aria-labelledby="scout-modal-title">
			<div class="flex items-start justify-between gap-3">
				<div class="flex items-center gap-2.5 min-w-0">
					<DivisionIcon division="scout" size="sm" badge />
					<div class="min-w-0">
						<h2 id="scout-modal-title" class="text-base font-extrabold" style="color: var(--ink-primary);">
							Minta Divisi Scout Cari Data Perusahaan
						</h2>
						<p class="text-xs mt-0.5 truncate" style="color: var(--ink-muted);">
							Order {order.order_code} · {order.client_name}
						</p>
					</div>
				</div>
				<button
					type="button"
					onclick={() => (showScoutModal = false)}
					class="btn-ghost p-1.5"
					aria-label="Tutup"
				>
					<X class="h-4 w-4" />
				</button>
			</div>

			<div class="space-y-3">
				<label class="block space-y-1">
					<span class="text-[11px] font-bold uppercase tracking-[0.06em]" style="color: var(--ink-muted);">
						Nama Perusahaan / Instansi <span style="color: var(--danger);">*</span>
					</span>
					<input
						type="text"
						class="archival-input w-full text-sm"
						bind:value={scoutCompanyName}
						placeholder="PT Telkom Indonesia Tbk / RSUD Dr. Soetomo"
					/>
				</label>

				<div class="grid grid-cols-1 sm:grid-cols-2 gap-3">
					<label class="block space-y-1">
						<span class="text-[11px] font-bold uppercase tracking-[0.06em]" style="color: var(--ink-muted);">
							URL Website (Opsional)
						</span>
						<input
							type="url"
							class="archival-input w-full text-xs"
							bind:value={scoutCompanyUrl}
							placeholder="https://perusahaan.co.id"
						/>
					</label>

					<label class="block space-y-1">
						<span class="text-[11px] font-bold uppercase tracking-[0.06em]" style="color: var(--ink-muted);">
							Kota / Wilayah (Opsional)
						</span>
						<input
							type="text"
							class="archival-input w-full text-xs"
							bind:value={scoutLocationHint}
							placeholder="Bandung, Jawa Barat"
						/>
					</label>
				</div>

				<label class="block space-y-1">
					<span class="text-[11px] font-bold uppercase tracking-[0.06em]" style="color: var(--ink-muted);">
						Prioritas
					</span>
					<select class="archival-input w-full text-xs" bind:value={scoutPriority}>
						<option value="normal">Normal (Antrean Reguler)</option>
						<option value="urgent">Urgent (Prioritas Teratas)</option>
					</select>
				</label>

				<label class="block space-y-1">
					<span class="text-[11px] font-bold uppercase tracking-[0.06em]" style="color: var(--ink-muted);">
						Catatan / Data Tambahan yang Dibutuhkan (Opsional)
					</span>
					<textarea
						rows="3"
						class="archival-input w-full text-xs"
						bind:value={scoutNotes}
						placeholder="Mis. Tolong fokus cari sejarah singkat, alamat kantor cabang, dan visi misi terbaru untuk BAB II."
					></textarea>
				</label>
			</div>

			<div class="rounded-xl border p-3 text-[11px]" style="border-color: rgba(2, 132, 199, 0.25); background-color: rgba(2, 132, 199, 0.06); color: var(--ink-secondary);">
				Hasil Scout langsung tersedia untuk Workers tanpa menunggu Inbox Permission — klik <strong>Terapkan ke Catatan</strong> saat selesai untuk memperbarui Source of Truth.
			</div>

			<div class="flex flex-wrap justify-end gap-2 pt-1">
				<button type="button" onclick={() => (showScoutModal = false)} class="btn-ghost text-xs">
					Batal
				</button>
				<button
					type="button"
					onclick={() => submitOrderScout(false)}
					disabled={busyAction !== null}
					class="btn-ghost text-xs font-bold"
				>
					{busyAction === 'scout-create' ? 'Mengirim...' : 'Kirim ke Antrean Scout'}
				</button>
				<button
					type="button"
					onclick={() => submitOrderScout(true)}
					disabled={busyAction !== null}
					class="btn-cobalt text-xs"
				>
					<Radar class="h-3.5 w-3.5" />
					{busyAction === 'scout-create-run' ? 'Scraping...' : 'Kirim & Scrape Sekarang'}
				</button>
			</div>
		</div>
	</div>
{/if}

{#if showStateModal && order}
	<div class="fixed inset-0 z-50 flex items-center justify-center p-4 bg-[#0F172A]/60 backdrop-blur-xs">
		<div class="paper-card w-full max-w-lg p-6" role="dialog" aria-modal="true">
			<form onsubmit={handleTransitionState} class="space-y-4">
				<div class="flex items-start justify-between gap-3">
					<div>
						<h2 class="text-base font-extrabold" style="color: var(--ink-primary);">
							Ubah / Kembalikan State — {order.order_code}
						</h2>
						<p class="text-xs mt-0.5" style="color: var(--ink-muted);">
							State aktif saat ini: <strong style="color: var(--ink-primary);">{ORDER_STATUS_META[order.status]?.label ?? order.status}</strong>
						</p>
					</div>
					<button type="button" onclick={() => (showStateModal = false)} class="btn-ghost p-1.5" aria-label="Tutup">
						<X class="h-4 w-4" />
					</button>
				</div>

				<label class="block space-y-1.5">
					<span class="text-[11px] font-bold uppercase tracking-[0.06em]" style="color: var(--ink-muted);">State Tujuan</span>
					<select class="archival-input w-full text-sm" bind:value={targetStatus}>
						{#each pipelineSteps as step, idx (step)}
							{#if step !== order.status}
								<option value={step}>
									0{idx + 1} · {ORDER_STATUS_META[step].label} ({idx < activeIdx ? '← Mundur / Revisi' : '→ Maju'})
								</option>
							{/if}
						{/each}
					</select>
				</label>

				<label class="block space-y-1.5">
					<span class="text-[11px] font-bold uppercase tracking-[0.06em]" style="color: var(--ink-muted);">Alasan / Catatan Eksekutif (Opsional)</span>
					<textarea
						rows="3"
						class="archival-input w-full text-xs"
						bind:value={stateReason}
						placeholder="Mis. Klien baru kirim foto kegiatan tambahan dan revisi bab 3."
					></textarea>
				</label>

				<label class="flex items-start gap-2 text-xs cursor-pointer" style="color: var(--ink-secondary);">
					<input type="checkbox" class="mt-0.5" bind:checked={archiveSnapshot} />
					<span>Arsipkan versi <code>.docx</code>, QA, dan catatan mentah saat ini ke <strong>Log Revisi</strong> (jika ada dan belum tersimpan).</span>
				</label>

				{#if isModalRollback}
					<div class="rounded-xl border p-3 text-xs bg-[#FEF08A]/25 border-[#FDE047] dark:bg-[#FEF08A]/10 dark:border-[#FEF08A]/30" style="color: var(--ink-primary);">
						<strong>Mundur / Revisi State:</strong> Semua permintaan ACC yang masih <em>pending</em> di Inbox untuk order ini akan otomatis ditutup supaya tim bisa mengirim ulang hasil terbaru.
					</div>
				{/if}

				<div class="flex justify-end gap-2 pt-1">
					<button type="button" onclick={() => (showStateModal = false)} class="btn-ghost">Batal</button>
					<button type="submit" disabled={busyAction === 'transition-state'} class="btn-cobalt">
						<RotateCcw class="h-3.5 w-3.5" />
						{busyAction === 'transition-state'
							? 'Memproses...'
							: isModalRollback
								? 'Kembalikan State'
								: 'Pindahkan State'}
					</button>
				</div>
			</form>
		</div>
	</div>
{/if}

{#if showDeleteConfirm && order}
	<div class="fixed inset-0 z-50 flex items-center justify-center p-4 bg-[#0F172A]/60 backdrop-blur-xs">
		<div class="paper-card w-full max-w-md p-6 space-y-4" role="dialog" aria-modal="true">
			<h2 class="text-base font-extrabold" style="color: var(--ink-primary);">Hapus Order {order.order_code}?</h2>
			<p class="text-sm" style="color: var(--ink-muted);">
				Seluruh file lampiran, riwayat revisi, dan hasil <code>.docx</code> akan ikut terhapus permanen.
			</p>
			<div class="flex justify-end gap-2">
				<button type="button" onclick={() => (showDeleteConfirm = false)} class="btn-ghost">Batal</button>
				<button type="button" onclick={handleDelete} disabled={busyAction === 'delete'} class="btn-danger">
					{busyAction === 'delete' ? 'Menghapus...' : 'Ya, Hapus Order'}
				</button>
			</div>
		</div>
	</div>
{/if}
