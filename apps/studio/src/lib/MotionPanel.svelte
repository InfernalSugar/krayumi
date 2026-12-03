<script lang="ts">
	/**
	 * A layer's motion keys: its opacity, position, size and turn on this frame. Moving a
	 * slider sets a key here (auto-key); the ease to the next key; the keys, to go to; remove
	 * the key here.
	 */
	import { EASES, motionAt, removeKey, setKey, type Ease, type Key } from './motion';

	let {
		name,
		keys,
		frame,
		ease = $bindable('inout'),
		onkeys,
		ongo,
		onclose
	}: {
		name: string;
		keys: Key[];
		/** the frame on show (within the cut) */
		frame: number;
		/** the ease new keys get */
		ease?: Ease;
		/** the keys changed: `preview` while a slider moves, then once more when let go */
		onkeys: (keys: Key[], preview: boolean) => void;
		ongo: (frame: number) => void;
		onclose: () => void;
	} = $props();

	const now = $derived(motionAt(keys, frame));
	const here = $derived(keys.find((k) => k.frame === frame) ?? null);
	const ROWS = [
		{ key: 'opacity', label: 'Opacity', min: 0, max: 100, k: 100, unit: '%' },
		{ key: 'x', label: 'Across', min: -2000, max: 2000, k: 1, unit: ' px' },
		{ key: 'y', label: 'Down', min: -2000, max: 2000, k: 1, unit: ' px' },
		{ key: 'scale', label: 'Size', min: 10, max: 400, k: 100, unit: '%' },
		{ key: 'angle', label: 'Turn', min: -180, max: 180, k: 1, unit: '°' }
	] as const;

	function put(patch: Partial<Key>, preview: boolean) {
		onkeys(
			setKey(keys, { ...now, ...(here ?? {}), frame, ease: here?.ease ?? ease, ...patch }),
			preview
		);
	}
</script>

<div class="motion" role="dialog" aria-label="Motion keys">
	<h3>Motion: {name}</h3>
	<p>
		{here ? `A key on frame ${frame + 1}` : `Frame ${frame + 1}: moving a slider sets a key here`}
	</p>
	{#each ROWS as r (r.key)}
		<label class="row">
			<span>{r.label} <b>{Math.round(now[r.key] * r.k)}{r.unit}</b></span>
			<input
				type="range"
				min={r.min}
				max={r.max}
				value={Math.round(now[r.key] * r.k)}
				aria-label={r.label}
				oninput={(e) => put({ [r.key]: +e.currentTarget.value / r.k }, true)}
				onchange={(e) => put({ [r.key]: +e.currentTarget.value / r.k }, false)}
			/>
		</label>
	{/each}
	<label class="row">
		<span>To the next key</span>
		<select
			value={here?.ease ?? ease}
			aria-label="Ease"
			onchange={(e) => {
				ease = e.currentTarget.value as Ease;
				if (here) put({ ease }, false);
			}}
		>
			{#each EASES as e (e.id)}
				<option value={e.id}>{e.label}</option>
			{/each}
		</select>
	</label>
	<div class="keys" role="group" aria-label="Keys">
		{#each keys as k (k.frame)}
			<button
				type="button"
				class="chip"
				aria-pressed={k.frame === frame}
				aria-label="Key on frame {k.frame + 1}"
				onclick={() => ongo(k.frame)}
			>
				{k.frame + 1}
			</button>
		{/each}
	</div>
	<div class="buttons">
		{#if here}
			<button type="button" class="chip" onclick={() => onkeys(removeKey(keys, frame), false)}>
				Remove this key
			</button>
		{/if}
		<button type="button" class="chip primary" onclick={onclose}>Done</button>
	</div>
</div>

<style>
	.motion {
		position: absolute;
		left: 16px;
		bottom: 16px;
		z-index: 20;
		width: 300px;
		padding: 14px 16px;
		border-radius: 20px;
		background: var(--pp-card, #fff);
		box-shadow: 0 8px 24px rgba(0, 0, 0, 0.16);
		display: flex;
		flex-direction: column;
		gap: 8px;
		font-size: 13px;
		color: var(--pp-ink, #16161a);
	}
	h3 {
		margin: 0;
		font: 800 16px var(--pp-font-display, sans-serif);
	}
	p {
		margin: 0;
		color: var(--pp-ink-muted, #666);
	}
	.row {
		display: flex;
		flex-direction: column;
		gap: 2px;
		font-weight: 600;
	}
	.keys,
	.buttons {
		display: flex;
		flex-wrap: wrap;
		gap: 6px;
	}
	.chip {
		border: 0;
		border-radius: 10px;
		padding: 6px 10px;
		background: #ecebe6;
		font: 600 13px var(--pp-font-body, sans-serif);
		cursor: pointer;
	}
	.chip[aria-pressed='true'],
	.primary {
		background: var(--pp-accent, #e8492f);
		color: #fff;
	}
</style>
