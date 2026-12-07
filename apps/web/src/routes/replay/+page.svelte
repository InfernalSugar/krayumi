<script lang="ts">
	/**
	 * A replay shared from the Krayumi app, explored stroke by stroke: open a `.krreplay`
	 * (or a link to one: /replay?src=https://…), scrub, step, play, see each stroke's
	 * brush, size, opacity, colour and speed. The creator's name stays on it. Drawn here
	 * with the same brush engine as the app, a layer each as the replay has them.
	 */
	import { onMount } from 'svelte';
	import { SvelteMap } from 'svelte/reactivity';
	import { page } from '$app/state';
	import Tile from '@krayumi/ui/Tile.svelte';
	import { loadBrush, loadEngine, PaintBrush, PaintCanvas } from '@krayumi/paint/brushes';
	import { readReplay, replaySource, strokeSpeed, type Replay } from '#lib/krreplay.js';

	let replay = $state<Replay | null>(null);
	let error = $state('');
	let loading = $state(false);
	/** strokes drawn now, and wanted (the scrubber) */
	let at = $state(0);
	let target = $state(0);
	let playing = $state(false);
	let el = $state<HTMLCanvasElement>();

	let memory: WebAssembly.Memory | null = null;
	let paint: PaintCanvas | null = null;
	let ids: number[] = [];
	const brushes = new SvelteMap<string, PaintBrush | null>();

	async function open(bytes: Uint8Array) {
		error = '';
		playing = false;
		try {
			const r = await readReplay(bytes);
			memory = await loadEngine();
			for (const id of new Set(r.strokes.map((s) => s.brushId))) {
				if (!brushes.has(id)) brushes.set(id, await loadBrush(id).catch(() => null));
			}
			replay = r;
			fresh();
			target = r.strokes.length;
		} catch (e) {
			error = e instanceof Error ? e.message : String(e);
			replay = null;
		}
	}

	/** A blank painter, a layer each (bottom first). */
	function fresh() {
		if (!replay) return;
		paint?.free();
		paint = new PaintCanvas(replay.width, replay.height);
		ids = replay.layers.map((_, i) =>
			i === 0 ? paint!.activeLayer : paint!.addLayerSilent(`layer ${i}`)
		);
		if (!ids.length) ids = [paint.activeLayer];
		at = 0;
	}

	function drawStroke(i: number) {
		const s = replay!.strokes[i];
		const b = brushes.get(s.brushId);
		if (!paint || !b) return;
		const li = replay!.layers.findIndex((l) => l[0] === s.layer);
		paint.setActiveLayer(ids[Math.max(0, li)] ?? ids[0]);
		const n = parseInt(s.color.slice(1), 16) || 0;
		b.setColor((n >> 16) & 255, (n >> 8) & 255, n & 255);
		b.setSizeScale(s.size);
		b.setOpacity(s.opacity);
		b.setEraser(s.eraser);
		if (!paint.beginStroke()) return;
		let last = s.points[0].t;
		for (const p of s.points) {
			paint.strokeTo(b, p.x, p.y, p.pressure, 0, 0, Math.max(0, (p.t - last) / 1000));
			last = p.t;
		}
		paint.endStroke(b);
	}

	/** Paints towards the scrubber, a frame's worth at a time; back means from the start. */
	function step() {
		if (!replay || !paint || !memory) return;
		if (target < at) fresh();
		const t0 = performance.now();
		while (at < target && performance.now() - t0 < 12) drawStroke(at++);
		show();
		if (at < target) requestAnimationFrame(step);
	}

	function show() {
		if (!paint || !memory || !el || !replay) return;
		const { width: w, height: h } = replay;
		const px = new Uint8ClampedArray(memory.buffer, paint.rgbaPtr(), w * h * 4).slice();
		el.getContext('2d')?.putImageData(new ImageData(px, w, h), 0, 0);
	}

	$effect(() => {
		void target;
		requestAnimationFrame(step);
	});

	// playing: a stroke every 1/12 s
	$effect(() => {
		if (!playing) return;
		const t = setInterval(() => {
			if (!replay || target >= replay.strokes.length) playing = false;
			else target += 1;
		}, 83);
		return () => clearInterval(t);
	});

	async function fromFile(e: Event) {
		const f = (e.target as HTMLInputElement).files?.[0];
		if (f) await open(new Uint8Array(await f.arrayBuffer()));
	}

	onMount(async () => {
		const src = replaySource(page.url.searchParams.get('src'), page.url.origin);
		if (!src) return;
		loading = true;
		try {
			const res = await fetch(src);
			if (!res.ok) throw new Error(`The replay couldn’t be fetched (${res.status}).`);
			await open(new Uint8Array(await res.arrayBuffer()));
		} catch (e) {
			error = e instanceof Error ? e.message : String(e);
		}
		loading = false;
	});

	const info = $derived.by(() => {
		if (!replay || at === 0) return null;
		const s = replay.strokes[at - 1];
		const sp = strokeSpeed(s);
		const layer = replay.layers.find((l) => l[0] === s.layer)?.[1] ?? '';
		return { s, sp, layer, missing: !brushes.get(s.brushId) };
	});
</script>

<svelte:head><title>{replay ? `${replay.title} · replay` : 'Replay'} · Krayumi</title></svelte:head>

<div class="pp-page">
	<span class="pp-eyebrow">Interactive replay</span>
	<h1>{replay ? replay.title : 'Watch a drawing being made'}</h1>
	{#if replay}
		<p class="by">By {replay.creator}</p>
	{/if}
	<div class="pp-bento">
		<Tile span={3}>
			{#if replay}
				<canvas
					bind:this={el}
					width={replay.width}
					height={replay.height}
					class="pic"
					aria-label="The drawing at stroke {at} of {replay.strokes.length}"
				></canvas>
				<input
					type="range"
					min="0"
					max={replay.strokes.length}
					bind:value={target}
					aria-label="Stroke"
					class="scrub"
				/>
				<div class="row">
					<button onclick={() => (target = Math.max(0, target - 1))}>◀ Stroke</button>
					<button class="primary" onclick={() => (playing = !playing)}>
						{playing ? 'Pause' : 'Play'}
					</button>
					<button onclick={() => (target = Math.min(replay!.strokes.length, target + 1))}>
						Stroke ▶
					</button>
					<span>Stroke {at} of {replay.strokes.length}</span>
				</div>
			{:else}
				<p>
					Open a <b>.krreplay</b> shared from the Krayumi app (Help › Replays… › Share this frame), or
					follow a link to one.
				</p>
				<input type="file" accept=".krreplay" onchange={fromFile} aria-label="Open a replay file" />
				{#if loading}<p>Fetching the replay…</p>{/if}
			{/if}
			{#if error}<p class="error" role="alert">{error}</p>{/if}
		</Tile>
		{#if info}
			<Tile>
				<h2>This stroke</h2>
				<ul>
					<li>
						<b>{info.s.brushId}</b>{info.s.eraser ? ' (eraser)' : ''}{info.missing
							? ' — not on this site, skipped'
							: ''}
					</li>
					<li>Size ×{info.s.size.toFixed(2)} · opacity {Math.round(info.s.opacity * 100)}%</li>
					<li>On “{info.layer}”</li>
					<li>{Math.round(info.sp.speed)} px a second, over {info.sp.secs.toFixed(1)} s</li>
					<li><span class="swatch" style="background: {info.s.color}"></span> {info.s.color}</li>
				</ul>
				<p class="note">To draw along with it, open the replay in the Krayumi app.</p>
			</Tile>
		{/if}
	</div>
</div>

<style>
	.by {
		margin-top: -0.5rem;
		opacity: 0.7;
	}
	.pic {
		width: 100%;
		height: auto;
		border-radius: 12px;
		background: #fff;
	}
	.scrub {
		width: 100%;
		margin: 0.75rem 0;
	}
	.row {
		display: flex;
		gap: 0.5rem;
		align-items: center;
		flex-wrap: wrap;
	}
	.swatch {
		display: inline-block;
		width: 1.2em;
		height: 1.2em;
		border-radius: 4px;
		vertical-align: middle;
	}
	.error {
		color: var(--pp-coral, #e8492f);
	}
	.note {
		opacity: 0.7;
		font-size: 0.9em;
	}
</style>
