<script lang="ts" module>
	import type { GroupSettings, ImportResult, LayerSettings } from './PaintCanvas.svelte';

	/** What the panel needs from the canvas (PaintCanvas's exported functions). */
	export interface LayerControls {
		selectLayer(id: number): void;
		addLayer(name?: string): void;
		duplicateLayer(id: number): void;
		deleteLayer(id: number): void;
		moveLayer(id: number, to: number): void;
		mergeDown(id: number): void;
		setLayer(id: number, patch: Partial<LayerSettings>): void;
		previewLayer(id: number, patch: Partial<LayerSettings>): void;
		commitLayer(): void;
		layerThumbnail(id: number, w: number, h: number): ImageData | null;
		addMask(id: number): void;
		deleteMask(id: number): void;
		applyMask(id: number): void;
		editMask(id: number, on: boolean): void;
		maskThumbnail(id: number, w: number, h: number): ImageData | null;
		moveLayerTo(id: number, to: number, group: number): void;
		importImage(file: Blob, name?: string): Promise<ImportResult>;
		addGroup(layer: number): number;
		setGroup(id: number, patch: Partial<GroupSettings>): void;
		previewGroup(id: number, patch: Partial<GroupSettings>): void;
		commitGroup(): void;
		ungroup(id: number): void;
		deleteGroup(id: number): void;
		mergeGroup(id: number): void;
		moveGroup(id: number, up: boolean): void;
		/** drawing assist on a layer (strokes snap to the guides) */
		setLayerAssist?(id: number, on: boolean): void;
		/** select what's on a layer; `op` 0 replace, 1 add, 2 subtract, 3 intersect */
		selectLayerContents?(id: number, op?: number): void;
		/** turn a text or line layer into a plain one */
		rasterizeLayer?(id: number): void;
		/** a new line (vector) layer above the current one */
		addLineLayer?(name?: string): void;
	}

	/** A stage a layer can be put in (the app's production stages). */
	export interface LayerStage {
		id: string;
		/** the stage's name */
		label: string;
		/** a short name for the layer list */
		short: string;
	}
</script>

<script lang="ts">
	import type { BlendMode, CanvasStatus, GroupInfo, LayerInfo } from './PaintCanvas.svelte';
	import {
		INNER,
		NO_STYLE,
		hasInner,
		innerDefault,
		SMART_FILTERS,
		type InnerEffect,
		type LayerStyle,
		type SmartFilter,
		type StrokePosition
	} from './layer-style';
	import { FILTERS, FILTER_GROUPS, filterInfo, pickFilter, type FilterKind } from './filters';
	import { BLENDS } from './blend-modes';
	import BlendMenu from './BlendMenu.svelte';
	import { untrack } from 'svelte';

	let {
		status,
		controls,
		aspect = 4 / 3,
		onadjustment,
		ontext,
		lineLayers = false,
		stages,
		stageOf,
		onstage,
		onsortstages,
		traceStagesOf,
		ontrace,
		onmotion,
		keyed,
		reference = 0,
		onlayermenu
	}: {
		status: CanvasStatus;
		controls: LayerControls | undefined;
		aspect?: number;
		/** open the Adjust panel: on the given adjustment layer, or (0) to make a new one */
		onadjustment?: (id: number) => void;
		/** change a text layer's text (the text tool on it) */
		ontext?: (id: number) => void;
		/** offer line (vector) layers (the screen has the Select line tool) */
		lineLayers?: boolean;
		/** production stages layers can be put in (none: no stages) */
		stages?: LayerStage[];
		/** a layer's stage (null: none) */
		stageOf?: (id: number) => string | null;
		/** put a layer in a stage (null: in none) */
		onstage?: (id: number, stage: string | null) => void;
		/** put the layers with no stage in one, guessed from their names */
		onsortstages?: () => void;
		/** the stages a new layer traced over a layer can go in (none: not offered) */
		traceStagesOf?: (id: number) => string[];
		/** a new layer in `stage` above a layer, timed as it is, to trace it on */
		ontrace?: (id: number, stage: string) => void;
		/** open a layer's motion keys (keyframed opacity, position, size, turn) */
		onmotion?: (id: number) => void;
		/** whether a layer has motion keys */
		keyed?: (id: number) => boolean;
		/** the reference layer (colouring stays inside its lines; 0 = none) */
		reference?: number;
		/** right-click a layer: its menu */
		onlayermenu?: (e: MouseEvent, id: number) => void;
	} = $props();
	let traceOpen = $state(false);
	const stageInfo = (id: number) => {
		const st = stageOf?.(id);
		return st ? (stages?.find((x) => x.id === st) ?? null) : null;
	};

	const MAX_LAYERS = 32;
	const TH = 36;
	const TW = $derived(Math.round(TH * aspect));

	/** top → bottom, as layer panels show them */
	const rows = $derived([...status.layers].reverse());
	const active = $derived(status.layers.find((l) => l.id === status.active) ?? null);
	const activeIndex = $derived(status.layers.findIndex((l) => l.id === status.active));

	// ---- layer style: changes preview live, and each slider drag is one undo step ----
	const look = $derived(active?.style ?? NO_STYLE);
	/** the active layer's style with one effect changed */
	function restyle<K extends keyof LayerStyle>(k: K, patch: Partial<LayerStyle[K]>): LayerStyle {
		return { ...look, [k]: { ...look[k], ...patch } };
	}
	function setStyle<K extends keyof LayerStyle>(k: K, patch: Partial<LayerStyle[K]>) {
		if (active) controls?.setLayer(active.id, { style: restyle(k, patch) });
	}
	function previewStyle<K extends keyof LayerStyle>(k: K, patch: Partial<LayerStyle[K]>) {
		if (active) controls?.previewLayer(active.id, { style: restyle(k, patch) });
	}
	/** an inner effect's settings (as they start, if it was never set) */
	const innerOf = (k: keyof LayerStyle): InnerEffect =>
		(look[k] as InnerEffect | undefined) ?? innerDefault(k);
	/** the active layer's style with an inner effect changed */
	function reinner(k: keyof LayerStyle, patch: InnerEffect): LayerStyle {
		return { ...look, [k]: { ...innerOf(k), ...patch } };
	}
	function setInner(k: keyof LayerStyle, patch: InnerEffect) {
		if (active) controls?.setLayer(active.id, { style: reinner(k, patch) });
	}
	function previewInner(k: keyof LayerStyle, patch: InnerEffect) {
		if (active) controls?.previewLayer(active.id, { style: reinner(k, patch) });
	}
	/** the active layer's smart filters */
	const smart = $derived(look.filters ?? []);
	function setFilters(list: SmartFilter[], preview = false) {
		if (!active) return;
		const style = { ...look, filters: list };
		if (preview) controls?.previewLayer(active.id, { style });
		else controls?.setLayer(active.id, { style });
	}
	const withFilter = (i: number, f: Partial<SmartFilter>) =>
		smart.map((x, j) => (j === i ? { ...x, ...f } : x));
	function moveFilter(i: number, by: number) {
		const list = [...smart];
		const [f] = list.splice(i, 1);
		list.splice(i + by, 0, f);
		setFilters(list);
	}
	/** how an inner effect's number shows: its name, range on the slider and unit */
	function innerSlider(name: string, lo: number, hi: number) {
		if (name === 'opacity') return { label: 'Opacity', min: 0, max: 100, k: 100, unit: '%' };
		if (name === 'depth') return { label: 'Depth', min: 10, max: 500, k: 100, unit: '%' };
		if (name === 'scale') return { label: 'Scale', min: lo, max: hi, k: 1, unit: ' px' };
		const label = name[0].toUpperCase() + name.slice(1);
		return { label, min: lo, max: hi, k: 1, unit: ' px' };
	}
	const POSITIONS: { id: StrokePosition; label: string }[] = [
		{ id: 'outside', label: 'Outside' },
		{ id: 'centre', label: 'Centre' },
		{ id: 'inside', label: 'Inside' }
	];

	let renaming = $state<number | null>(null);
	/** a group picked in the list (its settings show instead of the layer's) */
	let selectedGroup = $state<number | null>(null);
	let renamingGroup = $state<number | null>(null);
	let collapsed = $state<number[]>([]);
	const groupById = $derived(new Map(status.groups.map((g) => [g.id, g])));
	const group = $derived(selectedGroup !== null ? (groupById.get(selectedGroup) ?? null) : null);
	const isCollapsed = (gid: number) => collapsed.includes(gid);
	function toggleCollapsed(gid: number) {
		collapsed = isCollapsed(gid) ? collapsed.filter((x) => x !== gid) : [...collapsed, gid];
	}
	function finishGroupRename(g: GroupInfo, value: string) {
		renamingGroup = null;
		const name = value.trim();
		if (name && name !== g.name) controls?.setGroup(g.id, { name });
	}
	/** move the active layer one step; it takes the group of the layer it passes */
	function step(up: boolean) {
		if (!active) return;
		const to = activeIndex + (up ? 1 : -1);
		const passed = status.layers[to];
		if (passed) controls?.moveLayerTo(active.id, to, passed.group);
	}
	/** take the active layer out of its group (it lands just above the group) */
	function leaveGroup() {
		if (!active?.group) return;
		let top = activeIndex;
		while (status.layers[top + 1]?.group === active.group) top++;
		controls?.moveLayerTo(active.id, top, 0);
	}
	let picker: HTMLInputElement;
	let importMsg = $state('');
	function importMessage(r: ImportResult): string {
		return {
			ok: '',
			'too-many': 'You’ve reached the layer limit (32).',
			unreadable: 'That file couldn’t be opened as a picture.',
			busy: 'Finish what you’re doing first, then import again.',
			'too-big': 'That picture is too big (30 MB at most).'
		}[r];
	}
	async function importPicked() {
		const file = picker.files?.[0];
		picker.value = '';
		if (!file || !controls) return;
		importMsg = importMessage(await controls.importImage(file, file.name));
	}

	function pickLayer(id: number) {
		selectedGroup = null;
		picked = [];
		controls?.selectLayer(id);
	}

	/** more layers picked with the current one (Ctrl/⌘+click, Shift+click a range) */
	let picked = $state<number[]>([]);
	/** every picked layer, the current one first; none gone (a lone layer: just it) */
	const many = $derived.by(() => {
		const ids = new Set(status.layers.map((l) => l.id));
		const out = [status.active, ...picked].filter((id, i, a) => ids.has(id) && a.indexOf(id) === i);
		return out.length > 1 ? out : [];
	});
	/**
	 * (As in Photoshop: Ctrl/⌘+click on the name picks layers; on the thumbnail it selects
	 * what's on the layer, `contentsClick`.)
	 * Ctrl/⌘+click a layer's name: add it to the picked layers, or take it out; Shift+click:
	 * every layer from the current one to it. False for a plain click.
	 */
	function multiClick(e: MouseEvent, id: number): boolean {
		if (e.shiftKey && !(e.ctrlKey || e.metaKey)) {
			e.preventDefault();
			const order = rows.map((l) => l.id);
			const [a, b] = [order.indexOf(status.active), order.indexOf(id)];
			if (a < 0 || b < 0) return false;
			picked = order.slice(Math.min(a, b), Math.max(a, b) + 1);
			return true;
		}
		if (!(e.ctrlKey || e.metaKey)) return false;
		e.preventDefault();
		selectedGroup = null;
		const now = many.length ? many : [status.active];
		if (now.includes(id)) {
			// taken out: one of the others becomes the current layer
			const rest = now.filter((x) => x !== id);
			if (id === status.active) controls?.selectLayer(rest[0]);
			picked = rest;
		} else {
			picked = [...now, id];
			controls?.selectLayer(id);
		}
		return true;
	}
	// the current layer changed some other way (a new layer, undo, the canvas): one layer again
	$effect(() => {
		const a = status.active;
		untrack(() => {
			if (picked.length && !picked.includes(a)) picked = [];
		});
	});
	/** each picked layer, set the same */
	function setPicked(patch: { visible?: boolean; locked?: boolean }) {
		for (const id of many) controls?.setLayer(id, patch);
	}
	function deletePicked() {
		const ids = [...many];
		picked = [];
		// (never every layer: the bottom one stays)
		const bottom = status.layers[0]?.id;
		const gone = ids.length >= status.layers.length ? ids.filter((id) => id !== bottom) : ids;
		for (const id of gone) controls?.deleteLayer(id);
	}
	let dragging = $state<number | null>(null);
	let dropAt = $state<number | null>(null);
	/** preview canvases by layer id (not reactive state: written by the action below) */
	/**
	 * Ctrl/⌘+click a layer: select what's on it (as in Photoshop). With Shift it adds
	 * to the selection, with Alt it takes away, with both it keeps what's in both.
	 */
	function contentsClick(e: MouseEvent, id: number): boolean {
		if (!(e.ctrlKey || e.metaKey) || !controls?.selectLayerContents) return false;
		e.preventDefault();
		const op = e.shiftKey && e.altKey ? 3 : e.shiftKey ? 1 : e.altKey ? 2 : 0;
		controls.selectLayerContents(id, op);
		return true;
	}

	const thumbs: Record<number, HTMLCanvasElement> = {};
	const maskThumbs: Record<number, HTMLCanvasElement> = {};

	// redraw thumbnails after each change (one frame later, batched)
	let raf = 0;
	$effect(() => {
		void status.version;
		void TW;
		cancelAnimationFrame(raf);
		raf = requestAnimationFrame(() => {
			for (const l of status.layers) {
				const c = thumbs[l.id];
				const img = controls?.layerThumbnail(l.id, TW, TH);
				if (c && img) c.getContext('2d')?.putImageData(img, 0, 0);
				const mc = maskThumbs[l.id];
				const mimg = l.mask ? controls?.maskThumbnail(l.id, TW, TH) : null;
				if (mc && mimg) mc.getContext('2d')?.putImageData(mimg, 0, 0);
			}
		});
		return () => cancelAnimationFrame(raf);
	});

	function thumb(node: HTMLCanvasElement, id: number) {
		thumbs[id] = node;
		return { destroy: () => delete thumbs[id] };
	}
	function maskThumb(node: HTMLCanvasElement, id: number) {
		maskThumbs[id] = node;
		return { destroy: () => delete maskThumbs[id] };
	}

	function finishRename(l: LayerInfo, value: string) {
		renaming = null;
		const name = value.trim();
		if (name && name !== l.name) controls?.setLayer(l.id, { name });
	}

	/** rows are top → bottom; the engine counts from the bottom */
	const engineIndex = (rowIndex: number) => status.layers.length - 1 - rowIndex;

	/** Put the dragged layer in the gap before row `slot` (rows.length: below the last). */
	function drop(slot: number) {
		const from = rows.findIndex((r) => r.id === dragging);
		if (dragging !== null && from >= 0) {
			// (where it ends up, among the rows without it)
			const at = slot > from ? slot - 1 : slot;
			// dropped next to a layer: it joins that layer's group
			const by = rows[slot] ?? rows[slot - 1];
			if (at !== from || (by && by.group !== rows[from].group))
				controls?.moveLayerTo(dragging, engineIndex(at), by?.group ?? 0);
		}
		dragging = null;
		dropAt = null;
	}

	/**
	 * Dragging a layer: press it and move (a mouse or a pen). Pointer events, not the
	 * browser's drag and drop: the desktop app's window takes that for dropping files,
	 * so it never reached the list there, and a pen's tap started it by mistake.
	 */
	let press: { id: number; x: number; y: number; pointer: number } | null = null;
	/** a drag just ended: the click that follows isn't a click on the row */
	let swallowClick = false;
	function rowDown(e: PointerEvent, id: number) {
		if (e.button !== 0 || e.pointerType === 'touch' || renaming !== null) return;
		if ((e.target as HTMLElement).closest('input, select, textarea, .eye')) return;
		press = { id, x: e.clientX, y: e.clientY, pointer: e.pointerId };
		// (listening only while a layer is pressed: drawing elsewhere isn't touched)
		window.addEventListener('pointermove', rowMove);
		window.addEventListener('pointerup', rowUp);
		window.addEventListener('pointercancel', rowUp);
	}
	function stopListening() {
		window.removeEventListener('pointermove', rowMove);
		window.removeEventListener('pointerup', rowUp);
		window.removeEventListener('pointercancel', rowUp);
	}
	function rowMove(e: PointerEvent) {
		if (!press || e.pointerId !== press.pointer) return;
		if (dragging === null) {
			if (Math.hypot(e.clientX - press.x, e.clientY - press.y) < 6) return;
			dragging = press.id;
		}
		e.preventDefault();
		const row = document
			.elementFromPoint(e.clientX, e.clientY)
			?.closest<HTMLElement>('[data-layer-row]');
		// the gap the pointer is nearest: above a row (its top half) or below it
		if (row) {
			const r = row.getBoundingClientRect();
			dropAt = Number(row.dataset.layerRow) + (e.clientY > r.top + r.height / 2 ? 1 : 0);
		}
	}
	function rowUp(e: PointerEvent) {
		if (!press || e.pointerId !== press.pointer) return;
		press = null;
		stopListening();
		if (dragging === null) return;
		swallowClick = true;
		if (e.type === 'pointerup' && dropAt !== null) drop(dropAt);
		else dragging = dropAt = null;
	}
</script>

<div class="layers">
	<div class="actions" role="toolbar" aria-label="Layer actions">
		<button
			type="button"
			aria-label="New layer"
			title="New layer"
			disabled={status.layers.length >= MAX_LAYERS}
			onclick={() => controls?.addLayer()}
		>
			<svg viewBox="0 0 24 24" aria-hidden="true"><path d="M12 5v14M5 12h14" /></svg>
		</button>
		{#if lineLayers && controls?.addLineLayer}
			<button
				type="button"
				aria-label="New line layer"
				title="New line layer: every line stays editable (select, move, reshape, recolour, erase whole lines)"
				disabled={status.layers.length >= MAX_LAYERS}
				onclick={() => controls?.addLineLayer?.()}
			>
				<svg viewBox="0 0 24 24" aria-hidden="true">
					<path d="M4 17c3-7 7-10 13-10" /><circle cx="4" cy="17" r="1.6" /><circle
						cx="17"
						cy="7"
						r="1.6"
					/><path d="M18 14v6M15 17h6" />
				</svg>
			</button>
		{/if}
		<button
			type="button"
			aria-label="Duplicate layer"
			title="Duplicate layer"
			disabled={!active || status.layers.length >= MAX_LAYERS}
			onclick={() => active && controls?.duplicateLayer(active.id)}
		>
			<svg viewBox="0 0 24 24" aria-hidden="true">
				<rect x="8" y="8" width="12" height="12" rx="2" /><path d="M16 4H6a2 2 0 0 0-2 2v10" />
			</svg>
		</button>
		<button
			type="button"
			aria-label="Merge down"
			title="Merge into the layer below"
			disabled={activeIndex <= 0}
			onclick={() => active && controls?.mergeDown(active.id)}
		>
			<svg viewBox="0 0 24 24" aria-hidden="true"><path d="M12 4v12M6 10l6 6 6-6M5 20h14" /></svg>
		</button>
		<button
			type="button"
			aria-label="Move layer up"
			title="Move up"
			disabled={!active || activeIndex >= status.layers.length - 1}
			onclick={() => step(true)}
		>
			<svg viewBox="0 0 24 24" aria-hidden="true"><path d="M12 19V5M6 11l6-6 6 6" /></svg>
		</button>
		<button
			type="button"
			aria-label="Move layer down"
			title="Move down"
			disabled={!active || activeIndex <= 0}
			onclick={() => step(false)}
		>
			<svg viewBox="0 0 24 24" aria-hidden="true"><path d="M12 5v14M6 13l6 6 6-6" /></svg>
		</button>
		{#if onadjustment}
			<button
				type="button"
				aria-label="New adjustment layer"
				title="New adjustment layer: curves, levels, colour or a gradient map over everything below, changeable later"
				disabled={status.layers.length >= MAX_LAYERS}
				onclick={() => onadjustment?.(0)}
			>
				<svg viewBox="0 0 24 24" aria-hidden="true">
					<circle cx="12" cy="12" r="8" /><path d="M12 4a8 8 0 0 1 0 16Z" />
				</svg>
			</button>
		{/if}
		<button
			type="button"
			aria-label="Import picture"
			title="Import a picture as a new layer (it stays on this device)"
			disabled={status.layers.length >= MAX_LAYERS}
			onclick={() => picker.click()}
		>
			<svg viewBox="0 0 24 24" aria-hidden="true">
				<rect x="3" y="5" width="18" height="14" rx="2" /><circle cx="9" cy="10" r="1.6" /><path
					d="M21 16l-5-5-9 8"
				/>
			</svg>
		</button>
		<input
			bind:this={picker}
			class="file"
			type="file"
			accept="image/*"
			tabindex="-1"
			aria-hidden="true"
			onchange={importPicked}
		/>
		<button
			type="button"
			class="danger"
			aria-label="Delete layer"
			title="Delete layer"
			disabled={status.layers.length <= 1}
			onclick={() => active && controls?.deleteLayer(active.id)}
		>
			<svg viewBox="0 0 24 24" aria-hidden="true">
				<path d="M4 7h16M6 7l1 13h10l1-13M9 7V4h6v3" />
			</svg>
		</button>
	</div>

	{#if importMsg}<p class="import-msg" role="alert">{importMsg}</p>{/if}

	{#if group}
		<div class="settings" role="group" aria-label="Group {group.name}">
			<p class="group-title">Group: <b>{group.name}</b></p>
			<label class="field">
				<span>Group opacity <b>{Math.round(group.opacity * 100)}%</b></span>
				<input
					type="range"
					min="0"
					max="100"
					value={Math.round(group.opacity * 100)}
					aria-label="Group opacity"
					oninput={(e) =>
						controls?.previewGroup(group.id, { opacity: +e.currentTarget.value / 100 })}
					onchange={() => controls?.commitGroup()}
				/>
			</label>
			<div class="toggles">
				<button type="button" class="chip" onclick={() => controls?.moveGroup(group.id, true)}>
					Move up
				</button>
				<button type="button" class="chip" onclick={() => controls?.moveGroup(group.id, false)}>
					Move down
				</button>
				<button
					type="button"
					class="chip"
					title="Keep the layers, remove the group"
					onclick={() => {
						controls?.ungroup(group.id);
						selectedGroup = null;
					}}
				>
					Ungroup
				</button>
				<button
					type="button"
					class="chip"
					title="Flatten the group into one layer"
					onclick={() => {
						controls?.mergeGroup(group.id);
						selectedGroup = null;
					}}
				>
					Merge group
				</button>
				<button
					type="button"
					class="chip"
					title="Delete the group and its layers"
					disabled={status.layers.every((l) => l.group === group.id)}
					onclick={() => {
						controls?.deleteGroup(group.id);
						selectedGroup = null;
					}}
				>
					Delete group
				</button>
			</div>
		</div>
	{:else if many.length}
		{@const hidden = many.some((id) => !status.layers.find((l) => l.id === id)?.visible)}
		{@const locked = many.every((id) => status.layers.find((l) => l.id === id)?.locked)}
		<div class="settings" role="group" aria-label="Picked layers">
			<p class="many">{many.length} layers picked</p>
			<div class="toggles">
				<button type="button" class="chip" onclick={() => setPicked({ visible: hidden })}>
					{hidden ? 'Show all' : 'Hide all'}
				</button>
				<button type="button" class="chip" onclick={() => setPicked({ locked: !locked })}>
					{locked ? 'Unlock all' : 'Lock all'}
				</button>
				<button type="button" class="chip" onclick={deletePicked}>Delete</button>
				<button type="button" class="chip" onclick={() => (picked = [])}>Done</button>
			</div>
		</div>
	{:else if active}
		<div class="settings">
			<div class="field">
				<span>Blend</span>
				<BlendMenu
					label="Blend"
					value={active.blend}
					onpreview={(m) => controls?.previewLayer(active.id, { blend: m })}
					oncancel={() => controls?.commitLayer()}
					onchange={(m) => {
						controls?.previewLayer(active.id, { blend: m });
						controls?.commitLayer();
					}}
				/>
			</div>
			<label class="field grow opacity">
				<span>Opacity <b>{Math.round(active.opacity * 100)}%</b></span>
				<input
					type="range"
					min="0"
					max="100"
					value={Math.round(active.opacity * 100)}
					oninput={(e) =>
						controls?.previewLayer(active.id, { opacity: +e.currentTarget.value / 100 })}
					onchange={() => controls?.commitLayer()}
				/>
			</label>
			{#if stages?.length && onstage}
				<label class="field">
					<span>Stage</span>
					<select
						value={stageOf?.(active.id) ?? ''}
						title="The production stage this layer belongs to (none: it shows in every stage)"
						onchange={(e) => onstage?.(active.id, e.currentTarget.value || null)}
					>
						<option value="">None</option>
						{#each stages as st (st.id)}<option value={st.id}>{st.label}</option>{/each}
					</select>
				</label>
				{#if onsortstages}
					<button
						type="button"
						class="chip"
						title="Put each layer with no stage in one, guessed from its name"
						onclick={() => onsortstages?.()}
					>
						Sort layers into stages
					</button>
				{/if}
				{#if ontrace && traceStagesOf}
					{@const next = (stages ?? []).filter((st) => traceStagesOf(active.id).includes(st.id))}
					{#if next.length}
						<details class="trace" bind:open={traceOpen}>
							<summary
								title="A new layer above this one in a later stage, with an empty drawing wherever this one has a drawing, held as long: trace them in turn"
							>
								New layer from this
							</summary>
							<div class="toggles">
								{#each next as st (st.id)}
									<button
										type="button"
										class="chip"
										aria-label="New {st.label} layer from this"
										title="A new {st.label} layer above this one, timed as this one is"
										onclick={() => {
											traceOpen = false;
											ontrace(active.id, st.id);
										}}
									>
										{st.label}
									</button>
								{/each}
							</div>
						</details>
					{/if}
				{/if}
			{/if}
			<div class="toggles">
				{#if onmotion && !active.adjust}
					<button
						type="button"
						class="chip"
						aria-pressed={!!keyed?.(active.id)}
						title="Motion keys: fade, move, size or turn this layer across the cut on keys"
						onclick={() => onmotion(active.id)}
					>
						Motion
					</button>
				{/if}
				<button
					type="button"
					class="chip"
					aria-pressed={active.locked}
					title="Lock: no painting on this layer"
					onclick={() => controls?.setLayer(active.id, { locked: !active.locked })}
				>
					Lock
				</button>
				<button
					type="button"
					class="chip"
					aria-pressed={active.alphaLock}
					title="Alpha lock: paint only where this layer already has paint"
					onclick={() => controls?.setLayer(active.id, { alphaLock: !active.alphaLock })}
				>
					Alpha lock
				</button>
				<button
					type="button"
					class="chip"
					aria-pressed={active.clip}
					disabled={status.layers[0]?.id === active.id}
					title="Clipping mask: only show where the layer below has paint"
					onclick={() => controls?.setLayer(active.id, { clip: !active.clip })}
				>
					Clip to below
				</button>
				{#if controls?.setLayerAssist}
					<button
						type="button"
						class="chip"
						aria-pressed={!!active.assist}
						title="Guide snap: strokes on this layer snap to the grid, isometric or perspective guide"
						onclick={() => controls?.setLayerAssist?.(active.id, !active.assist)}
					>
						Guide snap
					</button>
				{/if}
				{#if controls?.selectLayerContents}
					<button
						type="button"
						class="chip"
						title="Select what's on this layer (or Ctrl+click its picture)"
						onclick={() => controls?.selectLayerContents?.(active.id)}
					>
						Select contents
					</button>
				{/if}
				{#if active.group}
					<button
						type="button"
						class="chip"
						title="Take this layer out of its group"
						onclick={leaveGroup}
					>
						Leave group
					</button>
				{:else}
					<button
						type="button"
						class="chip"
						title="Put this layer in a new group"
						onclick={() => {
							const gid = controls?.addGroup(active.id);
							if (gid) selectedGroup = null;
						}}
					>
						New group
					</button>
				{/if}
				{#if active.lines && controls?.rasterizeLayer}
					<button
						type="button"
						class="chip"
						title="Make this line layer a plain layer of pixels (its lines can’t be selected and changed after that; a plain layer can’t become a line layer)"
						onclick={() => controls?.rasterizeLayer?.(active.id)}
					>
						Convert to pixels
					</button>
				{/if}
				{#if active.text && controls?.rasterizeLayer}
					<button
						type="button"
						class="chip"
						title="Make this text layer a plain layer to paint on (its text can’t be changed after that)"
						onclick={() => controls?.rasterizeLayer?.(active.id)}
					>
						Rasterize
					</button>
				{/if}
				{#if active.mask}
					<button
						type="button"
						class="chip"
						aria-pressed={active.editingMask}
						title="Paint on the mask: black hides, white shows"
						onclick={() => controls?.editMask(active.id, !active.editingMask)}
					>
						Edit mask
					</button>
					<button
						type="button"
						class="chip"
						title="Bake the mask into the layer"
						onclick={() => controls?.applyMask(active.id)}
					>
						Apply mask
					</button>
					<button
						type="button"
						class="chip"
						title="Remove the mask (everything shows again)"
						onclick={() => controls?.deleteMask(active.id)}
					>
						Delete mask
					</button>
				{:else}
					<button
						type="button"
						class="chip"
						title="Layer mask: hide parts of this layer without erasing them"
						onclick={() => {
							controls?.addMask(active.id);
							controls?.editMask(active.id, true);
						}}
					>
						Add mask
					</button>
				{/if}
			</div>
			{#if active.editingMask}
				<p class="mask-hint" role="status">Painting on the mask: black hides, white shows.</p>
			{/if}
			{#if !active.adjust}
				<details
					class="style"
					open={look.stroke.on ||
						look.shadow.on ||
						look.glow.on ||
						hasInner(look) ||
						(look.filters?.length ?? 0) > 0}
				>
					<summary>Layer style</summary>
					<div class="effect">
						<button
							type="button"
							class="chip"
							aria-pressed={look.stroke.on}
							title="Outline the paint on this layer"
							onclick={() => setStyle('stroke', { on: !look.stroke.on })}
						>
							Stroke
						</button>
						{#if look.stroke.on}
							<label class="field">
								<span>Colour</span>
								<input
									type="color"
									value={look.stroke.colour}
									aria-label="Stroke colour"
									oninput={(e) => previewStyle('stroke', { colour: e.currentTarget.value })}
									onchange={() => controls?.commitLayer()}
								/>
							</label>
							<label class="field">
								<span>Position</span>
								<select
									value={look.stroke.position}
									onchange={(e) =>
										setStyle('stroke', { position: e.currentTarget.value as StrokePosition })}
								>
									{#each POSITIONS as p (p.id)}<option value={p.id}>{p.label}</option>{/each}
								</select>
							</label>
							<label class="field grow">
								<span>Size <b>{look.stroke.size} px</b></span>
								<input
									type="range"
									min="1"
									max="100"
									value={look.stroke.size}
									oninput={(e) => previewStyle('stroke', { size: +e.currentTarget.value })}
									onchange={() => controls?.commitLayer()}
								/>
							</label>
							<label class="field grow">
								<span>Opacity <b>{Math.round(look.stroke.opacity * 100)}%</b></span>
								<input
									type="range"
									min="0"
									max="100"
									value={Math.round(look.stroke.opacity * 100)}
									oninput={(e) => previewStyle('stroke', { opacity: +e.currentTarget.value / 100 })}
									onchange={() => controls?.commitLayer()}
								/>
							</label>
						{/if}
					</div>
					<div class="effect">
						<button
							type="button"
							class="chip"
							aria-pressed={look.shadow.on}
							title="A soft shadow behind the paint"
							onclick={() => setStyle('shadow', { on: !look.shadow.on })}
						>
							Drop shadow
						</button>
						{#if look.shadow.on}
							<label class="field">
								<span>Colour</span>
								<input
									type="color"
									value={look.shadow.colour}
									aria-label="Shadow colour"
									oninput={(e) => previewStyle('shadow', { colour: e.currentTarget.value })}
									onchange={() => controls?.commitLayer()}
								/>
							</label>
							<label class="field grow">
								<span>Opacity <b>{Math.round(look.shadow.opacity * 100)}%</b></span>
								<input
									type="range"
									min="0"
									max="100"
									value={Math.round(look.shadow.opacity * 100)}
									oninput={(e) => previewStyle('shadow', { opacity: +e.currentTarget.value / 100 })}
									onchange={() => controls?.commitLayer()}
								/>
							</label>
							<label class="field grow">
								<span>Angle <b>{Math.round(look.shadow.angle)}°</b></span>
								<input
									type="range"
									min="0"
									max="359"
									value={Math.round(look.shadow.angle)}
									title="Where the light comes from"
									oninput={(e) => previewStyle('shadow', { angle: +e.currentTarget.value })}
									onchange={() => controls?.commitLayer()}
								/>
							</label>
							<label class="field grow">
								<span>Distance <b>{look.shadow.distance} px</b></span>
								<input
									type="range"
									min="0"
									max="200"
									value={look.shadow.distance}
									oninput={(e) => previewStyle('shadow', { distance: +e.currentTarget.value })}
									onchange={() => controls?.commitLayer()}
								/>
							</label>
							<label class="field grow">
								<span>Blur <b>{look.shadow.blur} px</b></span>
								<input
									type="range"
									min="0"
									max="100"
									value={look.shadow.blur}
									oninput={(e) => previewStyle('shadow', { blur: +e.currentTarget.value })}
									onchange={() => controls?.commitLayer()}
								/>
							</label>
						{/if}
					</div>
					<div class="effect">
						<button
							type="button"
							class="chip"
							aria-pressed={look.glow.on}
							title="A soft glow around the paint"
							onclick={() => setStyle('glow', { on: !look.glow.on })}
						>
							Outer glow
						</button>
						{#if look.glow.on}
							<label class="field">
								<span>Colour</span>
								<input
									type="color"
									value={look.glow.colour}
									aria-label="Glow colour"
									oninput={(e) => previewStyle('glow', { colour: e.currentTarget.value })}
									onchange={() => controls?.commitLayer()}
								/>
							</label>
							<label class="field grow">
								<span>Size <b>{look.glow.size} px</b></span>
								<input
									type="range"
									min="1"
									max="100"
									value={look.glow.size}
									oninput={(e) => previewStyle('glow', { size: +e.currentTarget.value })}
									onchange={() => controls?.commitLayer()}
								/>
							</label>
							<label class="field grow">
								<span>Opacity <b>{Math.round(look.glow.opacity * 100)}%</b></span>
								<input
									type="range"
									min="0"
									max="100"
									value={Math.round(look.glow.opacity * 100)}
									oninput={(e) => previewStyle('glow', { opacity: +e.currentTarget.value / 100 })}
									onchange={() => controls?.commitLayer()}
								/>
							</label>
						{/if}
					</div>
					{#each INNER as [key, label, fields] (key)}
						{@const e = innerOf(key)}
						<div class="effect">
							<button
								type="button"
								class="chip"
								aria-pressed={e.on === true}
								onclick={() => setInner(key, { on: e.on !== true })}
							>
								{label}
							</button>
							{#if e.on === true}
								{#each fields as [name, f] (name)}
									{#if f[0] === 'colour'}
										<label class="field">
											<span>{name === 'from' ? 'From' : name === 'to' ? 'To' : 'Colour'}</span>
											<input
												type="color"
												value={String(e[name])}
												aria-label="{label} {name}"
												oninput={(ev) => previewInner(key, { [name]: ev.currentTarget.value })}
												onchange={() => controls?.commitLayer()}
											/>
										</label>
									{:else if f[0] === 'kind'}
										<label class="field">
											<span>Pattern</span>
											<select
												value={String(e[name])}
												aria-label="{label} kind"
												onchange={(ev) => setInner(key, { [name]: ev.currentTarget.value })}
											>
												{#each f[1] as k (k)}
													<option value={k}>{k[0].toUpperCase() + k.slice(1)}</option>
												{/each}
											</select>
										</label>
									{:else if f[0] === 'angle'}
										<label class="field grow">
											<span>Angle <b>{Math.round(Number(e[name]))}°</b></span>
											<input
												type="range"
												min="0"
												max="359"
												value={Math.round(Number(e[name]))}
												oninput={(ev) => previewInner(key, { [name]: +ev.currentTarget.value })}
												onchange={() => controls?.commitLayer()}
											/>
										</label>
									{:else if f[0] === 'num'}
										{@const sl = innerSlider(name, f[1], f[2])}
										<label class="field grow">
											<span>{sl.label} <b>{Math.round(Number(e[name]) * sl.k)}{sl.unit}</b></span>
											<input
												type="range"
												min={sl.min}
												max={sl.max}
												value={Math.round(Number(e[name]) * sl.k)}
												oninput={(ev) =>
													previewInner(key, { [name]: +ev.currentTarget.value / sl.k })}
												onchange={() => controls?.commitLayer()}
											/>
										</label>
									{/if}
								{/each}
							{/if}
						</div>
					{/each}
					<div class="effect smart" role="group" aria-label="Smart filters">
						<span class="field"><b>Smart filters</b></span>
						{#each smart as f, i (i)}
							{@const info = filterInfo(f.kind)}
							<div class="smart-filter">
								<button
									type="button"
									class="chip"
									aria-pressed={f.on}
									title="Switch this filter on or off"
									onclick={() => setFilters(withFilter(i, { on: !f.on }))}
								>
									{info.label}
								</button>
								<select
									value={f.kind}
									aria-label="Smart filter {i + 1}"
									onchange={(e) =>
										setFilters(
											withFilter(i, {
												...pickFilter(e.currentTarget.value as FilterKind, f),
												on: f.on
											})
										)}
								>
									{#each FILTER_GROUPS as g (g)}
										<optgroup label={g}>
											{#each FILTERS.filter((x) => x.group === g) as x (x.id)}
												<option value={x.id}>{x.label}</option>
											{/each}
										</optgroup>
									{/each}
								</select>
								{#each info.sliders as sl (sl.key)}
									<label class="field grow">
										<span>{sl.label} <b>{Math.round(f[sl.key] * sl.scale)}{sl.unit}</b></span>
										<input
											type="range"
											min={sl.min}
											max={sl.max}
											value={Math.round(f[sl.key] * sl.scale)}
											oninput={(e) =>
												setFilters(
													withFilter(i, { [sl.key]: +e.currentTarget.value / sl.scale }),
													true
												)}
											onchange={() => controls?.commitLayer()}
										/>
									</label>
								{/each}
								<button
									type="button"
									class="chip"
									disabled={i === 0}
									aria-label="Move filter {i + 1} up"
									onclick={() => moveFilter(i, -1)}
								>
									↑
								</button>
								<button
									type="button"
									class="chip"
									disabled={i === smart.length - 1}
									aria-label="Move filter {i + 1} down"
									onclick={() => moveFilter(i, 1)}
								>
									↓
								</button>
								<button
									type="button"
									class="chip"
									aria-label="Remove filter {i + 1}"
									onclick={() => setFilters(smart.filter((_, j) => j !== i))}
								>
									✕
								</button>
							</div>
						{/each}
						<button
							type="button"
							class="chip"
							disabled={smart.length >= SMART_FILTERS}
							title="A filter kept on the layer: its paint stays as it is, and the filter can be changed or taken off any time"
							onclick={() => setFilters([...smart, { ...pickFilter('gaussian'), on: true }])}
						>
							Add smart filter
						</button>
					</div>
				</details>
			{/if}
		</div>
	{/if}

	<ul
		class="list"
		class:dragging={dragging !== null}
		aria-label="Layers, top to bottom"
		onclickcapture={(e) => {
			if (!swallowClick) return;
			swallowClick = false;
			e.stopPropagation();
			e.preventDefault();
		}}
	>
		{#each rows as l, i (l.id)}
			{@const g = l.group ? groupById.get(l.group) : undefined}
			{#if g && rows[i - 1]?.group !== g.id}
				<li class="group-row" class:active={selectedGroup === g.id}>
					<button
						type="button"
						class="eye"
						aria-pressed={g.visible}
						aria-label="{g.visible ? 'Hide' : 'Show'} group {g.name}"
						title={g.visible ? 'Hide group' : 'Show group'}
						onclick={() => controls?.setGroup(g.id, { visible: !g.visible })}
					>
						<svg viewBox="0 0 24 24" aria-hidden="true">
							{#if g.visible}
								<path d="M2 12s3.6-7 10-7 10 7 10 7-3.6 7-10 7S2 12 2 12Z" /><circle
									cx="12"
									cy="12"
									r="3"
								/>
							{:else}
								<path d="M3 3l18 18M6.6 6.6A17 17 0 0 0 2 12s3.6 7 10 7a9.6 9.6 0 0 0 5.4-1.6" />
							{/if}
						</svg>
					</button>
					<button
						type="button"
						class="fold"
						aria-expanded={!isCollapsed(g.id)}
						aria-label="{isCollapsed(g.id) ? 'Expand' : 'Collapse'} group {g.name}"
						onclick={() => toggleCollapsed(g.id)}
					>
						<svg viewBox="0 0 24 24" aria-hidden="true">
							<path d={isCollapsed(g.id) ? 'M9 6l6 6-6 6' : 'M6 9l6 6 6-6'} />
						</svg>
					</button>
					{#if renamingGroup === g.id}
						<!-- svelte-ignore a11y_autofocus -->
						<input
							class="rename"
							value={g.name}
							maxlength="60"
							aria-label="Group name"
							autofocus
							onblur={(e) => finishGroupRename(g, e.currentTarget.value)}
							onkeydown={(e) => {
								if (e.key === 'Enter') finishGroupRename(g, e.currentTarget.value);
								if (e.key === 'Escape') renamingGroup = null;
								e.stopPropagation();
							}}
						/>
					{:else}
						<button
							type="button"
							class="name"
							aria-current={selectedGroup === g.id ? 'true' : undefined}
							title="Select group · double-click to rename"
							onclick={() => (selectedGroup = selectedGroup === g.id ? null : g.id)}
							ondblclick={() => (renamingGroup = g.id)}
						>
							<span class="label">
								<svg class="folder" viewBox="0 0 24 24" aria-hidden="true">
									<path
										d="M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2Z"
									/>
								</svg>
								{g.name}
							</span>
							<span class="meta">
								{#if g.opacity < 1}{Math.round(g.opacity * 100)}%{/if}
							</span>
						</button>
					{/if}
				</li>
			{/if}
			{#if !(g && isCollapsed(g.id))}
				<li
					class:active={l.id === status.active && selectedGroup === null}
					class:picked={many.includes(l.id) && l.id !== status.active}
					class:member={!!g}
					class:clipped={l.clip}
					class:drop={dropAt === i && dragging !== l.id}
					class:drop-below={dropAt === rows.length && i === rows.length - 1}
					class:lifted={dragging === l.id}
					data-layer-row={i}
					onpointerdown={(e) => rowDown(e, l.id)}
					oncontextmenu={onlayermenu
						? (e) => {
								e.preventDefault();
								onlayermenu(e, l.id);
							}
						: undefined}
				>
					<button
						type="button"
						class="eye"
						aria-pressed={l.visible}
						aria-label="{l.visible ? 'Hide' : 'Show'} {l.name}"
						title={l.visible ? 'Hide' : 'Show'}
						onclick={() => controls?.setLayer(l.id, { visible: !l.visible })}
					>
						{#if l.visible}
							<svg viewBox="0 0 24 24" aria-hidden="true">
								<path d="M2 12s3.6-7 10-7 10 7 10 7-3.6 7-10 7S2 12 2 12Z" /><circle
									cx="12"
									cy="12"
									r="3"
								/>
							</svg>
						{:else}
							<svg viewBox="0 0 24 24" aria-hidden="true">
								<path
									d="M3 3l18 18M10.6 5.1A9.7 9.7 0 0 1 12 5c6.4 0 10 7 10 7a17 17 0 0 1-3.2 4M6.6 6.6A17 17 0 0 0 2 12s3.6 7 10 7a9.6 9.6 0 0 0 5.4-1.6"
								/>
							</svg>
						{/if}
					</button>
					{#if l.clip}
						<span
							class="clip-mark"
							title="Clipped to the layer below"
							aria-label="Clipped to the layer below"
							role="img"
						>
							↳
						</span>
					{/if}
					{#if l.adjust}
						<button
							type="button"
							class="thumb adjust-thumb"
							style="width:{TW}px;height:{TH}px"
							aria-label="Change the adjustment {l.name}"
							title="Adjustment layer: changes everything below it. Click to change it."
							onclick={() => onadjustment?.(l.id)}
						>
							<svg viewBox="0 0 24 24" aria-hidden="true">
								<circle cx="12" cy="12" r="8" /><path d="M12 4a8 8 0 0 1 0 16Z" />
							</svg>
						</button>
					{:else}
						<!-- (Ctrl+click: select its contents; the name button does the same from the keyboard) -->
						<canvas
							class="thumb"
							width={TW}
							height={TH}
							style="width:{TW}px;height:{TH}px"
							use:thumb={l.id}
							aria-hidden="true"
							title="Ctrl+click: select what's on this layer"
							onclick={(e) => contentsClick(e, l.id) || pickLayer(l.id)}
						></canvas>
					{/if}
					{#if l.mask}
						<button
							type="button"
							class="mask-btn"
							class:on={l.editingMask}
							aria-pressed={l.editingMask}
							aria-label="Edit the mask of {l.name}"
							title="Mask: click to paint on it"
							onclick={() => controls?.editMask(l.id, !l.editingMask)}
						>
							<canvas
								class="thumb mask-thumb"
								width={TW}
								height={TH}
								style="width:{TW}px;height:{TH}px"
								use:maskThumb={l.id}
								aria-hidden="true"
							></canvas>
						</button>
					{/if}
					{#if renaming === l.id}
						<!-- svelte-ignore a11y_autofocus -->
						<input
							class="rename"
							value={l.name}
							maxlength="60"
							aria-label="Layer name"
							autofocus
							onblur={(e) => finishRename(l, e.currentTarget.value)}
							onkeydown={(e) => {
								if (e.key === 'Enter') finishRename(l, e.currentTarget.value);
								if (e.key === 'Escape') renaming = null;
								e.stopPropagation();
							}}
						/>
					{:else}
						<button
							type="button"
							class="name"
							aria-current={l.id === status.active ? 'true' : undefined}
							title="Select · Ctrl+click: pick more layers · Shift+click: a range · double-click to rename"
							onclick={(e) =>
								multiClick(e, l.id) ||
								(l.editingMask ? controls?.editMask(l.id, false) : pickLayer(l.id))}
							ondblclick={() => (renaming = l.id)}
							onkeydown={(e) => {
								if (e.key === 'F2') renaming = l.id;
							}}
						>
							<span class="label">{l.name}</span>
							<span class="meta">
								{#if l.blend !== 'normal'}{BLENDS.find((b) => b.id === l.blend)?.label}{/if}
								{#if l.opacity < 1}{Math.round(l.opacity * 100)}%{/if}
								{#if l.assist}Guide snap{/if}
							</span>
						</button>
					{/if}
					{#if stageInfo(l.id)}
						{@const st = stageInfo(l.id)!}
						<span class="stage-badge" data-stage={st.id} title="Stage: {st.label}">
							{st.short}
						</span>
					{/if}
					{#if l.lines}
						<span class="badge line-badge" title="Line layer: its lines stay editable">
							<svg viewBox="0 0 24 24" aria-label="Line layer" role="img">
								<path d="M4 18c3-8 8-12 16-12" /><circle cx="4" cy="18" r="1.8" /><circle
									cx="20"
									cy="6"
									r="1.8"
								/>
							</svg>
						</span>
					{/if}
					{#if l.text}
						<button
							type="button"
							class="mini text-badge"
							aria-label="Change the text of {l.name}"
							title="Text layer: click to change the text"
							onclick={() => ontext?.(l.id)}
						>
							T
						</button>
					{/if}
					{#if l.id === reference}
						<span
							class="ref-badge"
							title="Reference: colouring on other layers stays inside its lines"
							aria-label="Reference layer"
							role="img"
						>
							Ref
						</span>
					{/if}
					{#if l.locked || l.alphaLock}
						<span class="badge" title={l.locked ? 'Locked' : 'Alpha locked'}>
							<svg viewBox="0 0 24 24" aria-label={l.locked ? 'Locked' : 'Alpha locked'} role="img">
								<rect x="5" y="11" width="14" height="9" rx="2" /><path
									d="M8 11V8a4 4 0 0 1 8 0v3"
								/>{#if l.alphaLock && !l.locked}<circle cx="12" cy="15.5" r="1.5" />{/if}
							</svg>
						</span>
					{/if}
					{#if l.id === status.active && renaming !== l.id}
						<button
							type="button"
							class="mini"
							aria-label="Rename {l.name}"
							title="Rename (F2)"
							onclick={() => (renaming = l.id)}
						>
							<svg viewBox="0 0 24 24" aria-hidden="true">
								<path d="M16.5 3.5a2.1 2.1 0 0 1 3 3L7 19l-4 1 1-4Z" />
							</svg>
						</button>
					{/if}
				</li>
			{/if}
		{/each}
		<li class="paper" aria-label="Paper (white background)">
			<span class="eye-space"></span>
			<span class="thumb paper-thumb" style="width:{TW}px;height:{TH}px"></span>
			<span class="label muted">Paper</span>
		</li>
	</ul>
</div>

<style>
	.layers {
		display: flex;
		flex-direction: column;
		gap: 12px;
	}
	svg {
		width: 18px;
		height: 18px;
		fill: none;
		stroke: currentColor;
		stroke-width: 2.2;
		stroke-linecap: round;
		stroke-linejoin: round;
	}
	.actions {
		display: flex;
		flex-wrap: wrap;
		gap: 4px;
	}
	.actions button,
	.eye,
	.mini {
		display: grid;
		place-items: center;
		width: 40px;
		height: 40px;
		border: 0;
		border-radius: 12px;
		background: var(--pp-surface-sunk);
		color: var(--pp-ink);
		cursor: pointer;
	}
	.actions button:disabled {
		opacity: 0.35;
		cursor: not-allowed;
	}
	.actions .danger:not(:disabled):hover {
		background: var(--pp-accent-strong);
		color: #fff;
	}
	.settings {
		display: flex;
		flex-wrap: wrap;
		gap: 10px 14px;
		align-items: end;
		padding: 12px;
		border-radius: 16px;
		background: var(--pp-surface-sunk);
	}
	.field {
		display: flex;
		flex-direction: column;
		gap: 4px;
		font-size: 13px;
		font-weight: 600;
		color: var(--pp-ink-2);
	}
	.field.grow {
		flex: 1 1 140px;
	}
	/* (26 blend modes, some with long names: the menu is wider than the old seven's, and
	   Opacity still fits beside it in a narrow panel) */
	.field select {
		max-width: 8.5rem;
	}
	.field.grow.opacity {
		flex-basis: 110px;
		min-width: 0;
	}
	.field.grow.opacity input {
		width: 100%;
		min-width: 0;
	}
	.field input {
		accent-color: var(--pp-accent);
	}
	select {
		min-height: 36px;
		padding: 4px 8px;
		border: 1px solid var(--pp-track);
		border-radius: 10px;
		background: var(--pp-surface);
		color: var(--pp-ink);
		font: 500 14px var(--pp-font-body);
	}
	.toggles {
		display: flex;
		flex-wrap: wrap;
		gap: 6px;
	}
	.chip {
		min-height: 36px;
		padding: 6px 12px;
		border: 0;
		border-radius: 999px;
		background: var(--pp-surface);
		color: var(--pp-ink);
		font: 600 13px var(--pp-font-body);
		cursor: pointer;
	}
	.chip[aria-pressed='true'] {
		background: var(--pp-ink);
		color: var(--pp-on-ink);
	}
	.list {
		list-style: none;
		margin: 0;
		padding: 0;
		display: flex;
		flex-direction: column;
		gap: 4px;
		max-height: 340px;
		overflow-y: auto;
	}
	li {
		display: flex;
		align-items: center;
		gap: 8px;
		padding: 4px;
		border-radius: 14px;
		border: 2px solid transparent;
	}
	li.active {
		background: var(--pp-surface-sunk);
		border-color: var(--pp-ink);
	}
	li.picked {
		background: var(--pp-surface-sunk);
		border-color: var(--pp-accent);
	}
	.many {
		margin: 0 0 8px;
		font: 600 13px var(--pp-font-body);
		color: var(--pp-ink);
	}
	li.drop {
		border-top-color: var(--pp-accent);
	}
	li.drop-below {
		border-bottom-color: var(--pp-accent);
	}
	/* (a layer being dragged, and no text selected along the way) */
	.list.dragging {
		user-select: none;
		-webkit-user-select: none;
		cursor: grabbing;
	}
	li.lifted {
		opacity: 0.55;
	}
	.eye {
		flex: none;
		background: transparent;
	}
	.eye[aria-pressed='false'] {
		color: var(--pp-muted);
	}
	.thumb {
		flex: none;
		border-radius: 6px;
		border: 1px solid var(--pp-track);
		/* checkerboard = transparent (the app can set its colour and size) */
		background: repeating-conic-gradient(var(--pp-checker, #e9e6de) 0 25%, #fff 0 50%) 0 0 /
			var(--pp-checker-size, 10px) var(--pp-checker-size, 10px);
	}
	.file {
		display: none;
	}
	.import-msg {
		margin: 0;
		font-size: 13px;
		font-weight: 600;
		color: var(--pp-accent-strong);
	}
	.mask-btn {
		flex: none;
		display: grid;
		padding: 0;
		border: 0;
		border-radius: 8px;
		background: transparent;
		cursor: pointer;
	}
	.mask-btn.on {
		outline: 2px solid var(--pp-accent-strong);
		outline-offset: 1px;
	}
	.adjust-thumb {
		display: grid;
		place-items: center;
		padding: 0;
		border: 0;
		cursor: pointer;
	}
	.adjust-thumb svg {
		width: 22px;
		height: 22px;
		fill: none;
		stroke: currentColor;
		stroke-width: 2;
	}
	.adjust-thumb svg path {
		fill: currentColor;
	}
	.mask-thumb {
		background: #fff;
	}
	.style {
		flex: 1 1 100%;
	}
	.trace {
		flex: 1 1 100%;
	}
	.trace summary,
	.style summary {
		min-height: 32px;
		font-size: 13px;
		font-weight: 600;
		color: var(--pp-ink-2);
		cursor: pointer;
	}
	.smart-filter {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 6px;
		width: 100%;
	}
	.effect {
		display: flex;
		flex-wrap: wrap;
		gap: 8px 14px;
		align-items: end;
		padding: 8px 0;
	}
	.effect input[type='color'] {
		width: 44px;
		height: 32px;
		padding: 0;
		border: 1px solid var(--pp-track);
		border-radius: 8px;
		background: var(--pp-surface);
	}
	.mask-hint {
		margin: 6px 0 0;
		font-size: 13px;
		font-weight: 600;
		color: var(--pp-ink-2);
	}
	.paper-thumb {
		background: #fff;
	}
	.name {
		flex: 1;
		min-width: 0;
		min-height: 40px;
		display: flex;
		flex-direction: column;
		align-items: flex-start;
		justify-content: center;
		padding: 0 4px;
		border: 0;
		background: none;
		color: var(--pp-ink);
		text-align: left;
		cursor: pointer;
	}
	.label {
		max-width: 100%;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
		font: 600 14px var(--pp-font-body);
	}
	.meta {
		font-size: 12px;
		color: var(--pp-muted);
	}
	.meta:empty {
		display: none;
	}
	.rename {
		flex: 1;
		min-width: 0;
		min-height: 36px;
		padding: 4px 8px;
		border: 2px solid var(--pp-accent);
		border-radius: 10px;
		font: 600 14px var(--pp-font-body);
		background: var(--pp-surface);
		color: var(--pp-ink);
	}
	li.member {
		margin-left: 14px;
		border-left: 2px solid var(--pp-track);
		border-radius: 0 14px 14px 0;
	}
	li.member.active {
		border-left-color: var(--pp-ink);
	}
	.group-row {
		background: var(--pp-surface-sunk);
	}
	.fold {
		flex: none;
		width: 28px;
		background: transparent;
	}
	.folder {
		width: 16px;
		height: 16px;
		vertical-align: -3px;
		margin-right: 4px;
	}
	.group-title {
		margin: 0 0 6px;
		font-size: 14px;
	}
	li.clipped {
		padding-left: 18px;
	}
	.ref-badge {
		flex: none;
		padding: 0 5px;
		border-radius: 6px;
		font-size: 10px;
		font-weight: 600;
		line-height: 16px;
		color: var(--pp-accent-strong);
		background: color-mix(in srgb, var(--pp-accent) 18%, transparent);
	}
	.clip-mark {
		flex: none;
		color: var(--pp-accent-strong);
		font-weight: 800;
	}
	.badge {
		flex: none;
		display: grid;
		place-items: center;
		color: var(--pp-muted);
	}
	.stage-badge {
		flex: none;
		padding: 2px 6px;
		border-radius: 999px;
		background: var(--pp-surface-sunk);
		color: var(--pp-ink-2);
		font: 700 11px var(--pp-font-body);
		white-space: nowrap;
	}
	.mini {
		flex: none;
		width: 32px;
		height: 32px;
		background: transparent;
	}
	.text-badge {
		font: 700 15px var(--pp-font-display, serif);
	}
	.eye-space {
		flex: none;
		width: 40px;
	}
	.muted {
		color: var(--pp-muted);
	}
</style>
