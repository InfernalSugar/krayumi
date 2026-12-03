<script lang="ts">
	import { tick } from 'svelte';
	import type { BlendMode } from './PaintCanvas.svelte';
	import { BLEND_GROUPS } from './blend-modes';

	/**
	 * A blend mode picker: a button, and a short list under it that scrolls (the wheel, the
	 * arrow keys), its modes in Photoshop's groups. Hovering or arrowing a mode previews it;
	 * Escape or clicking away goes back to the one there was.
	 */
	let {
		value,
		label,
		title,
		dark = false,
		onchange,
		onpreview,
		oncancel
	}: {
		value: BlendMode;
		/** what it's for (read out, and shown before it) */
		label: string;
		title?: string;
		/** on the dark tool bar */
		dark?: boolean;
		onchange: (mode: BlendMode) => void;
		/** show a mode for now (the list closing unpicked shows the one it opened on again) */
		onpreview?: (mode: BlendMode) => void;
		/** the list closed with nothing picked (after the preview went back) */
		oncancel?: () => void;
	} = $props();

	const all = BLEND_GROUPS.flatMap((g) => g.modes);
	/** the mode when the list opened (`value` follows a preview meanwhile) */
	let start = $state<BlendMode | null>(null);
	const shown = $derived(start ?? value);
	const name = $derived(all.find((m) => m.id === shown)?.label ?? shown);
	const uid = `blend-${Math.random().toString(36).slice(2, 9)}`;

	let open = $state(false);
	let lit = $state<BlendMode>('normal');
	let button: HTMLButtonElement | undefined = $state();
	let list: HTMLDivElement | undefined = $state();
	let at = $state({ left: 0, top: 0, up: false });

	async function show() {
		if (!button) return;
		const r = button.getBoundingClientRect();
		// (opens upward when there's no room under it)
		const up = r.bottom + 260 > window.innerHeight && r.top > 260;
		at = { left: r.left, top: up ? r.top - 6 : r.bottom + 6, up };
		lit = value;
		start = value;
		open = true;
		await tick();
		list?.querySelector<HTMLElement>(`[data-mode="${value}"]`)?.scrollIntoView({ block: 'center' });
		list?.focus();
	}

	function close(keep: boolean) {
		if (!open) return;
		open = false;
		const was = start;
		start = null;
		if (!keep && was) {
			if (onpreview) onpreview(was);
			oncancel?.();
		}
		button?.focus();
	}

	function pick(m: BlendMode) {
		open = false;
		start = null;
		onchange(m);
		button?.focus();
	}

	function light(m: BlendMode, scroll = false) {
		lit = m;
		onpreview?.(m);
		if (scroll)
			list?.querySelector<HTMLElement>(`[data-mode="${m}"]`)?.scrollIntoView({ block: 'nearest' });
	}

	function key(e: KeyboardEvent) {
		const i = all.findIndex((m) => m.id === lit);
		if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
			e.preventDefault();
			const j = Math.min(all.length - 1, Math.max(0, i + (e.key === 'ArrowDown' ? 1 : -1)));
			light(all[j].id, true);
		} else if (e.key === 'Home' || e.key === 'End') {
			e.preventDefault();
			light(all[e.key === 'Home' ? 0 : all.length - 1].id, true);
		} else if (e.key === 'Enter' || e.key === ' ') {
			e.preventDefault();
			pick(lit);
		} else if (e.key === 'Escape' || e.key === 'Tab') {
			e.preventDefault();
			close(false);
		}
	}
</script>

<svelte:window
	onpointerdown={(e) => {
		if (open && !list?.contains(e.target as Node) && !button?.contains(e.target as Node))
			close(false);
	}}
	onresize={() => close(false)}
/>

<button
	type="button"
	class="blend-btn"
	class:dark
	bind:this={button}
	aria-label="{label}: {name}"
	aria-haspopup="listbox"
	aria-expanded={open}
	aria-controls={open ? uid : undefined}
	{title}
	onclick={() => (open ? close(false) : show())}
	onkeydown={(e) => {
		if (!open && (e.key === 'ArrowDown' || e.key === 'ArrowUp')) {
			e.preventDefault();
			show();
		}
	}}
>
	<span class="name">{name}</span>
	<svg viewBox="0 0 24 24" aria-hidden="true"><path d="m7 10 5 5 5-5" /></svg>
</button>

{#if open}
	<div
		class="blend-list"
		class:dark
		class:up={at.up}
		id={uid}
		role="listbox"
		tabindex="-1"
		aria-label={label}
		aria-activedescendant="{uid}-{lit}"
		style="left: {at.left}px; top: {at.top}px"
		bind:this={list}
		onkeydown={key}
		onpointerleave={() => start && onpreview?.(start)}
	>
		{#each BLEND_GROUPS as g (g.name)}
			<div class="group" role="presentation">{g.name}</div>
			{#each g.modes as m (m.id)}
				<div
					class="opt"
					class:lit={lit === m.id}
					id="{uid}-{m.id}"
					data-mode={m.id}
					role="option"
					tabindex="-1"
					aria-selected={shown === m.id}
					onpointerenter={() => light(m.id)}
					onclick={() => pick(m.id)}
					onkeydown={key}
				>
					{m.label}
					{#if shown === m.id}<span class="tick" aria-hidden="true">✓</span>{/if}
				</div>
			{/each}
		{/each}
	</div>
{/if}

<style>
	.blend-btn {
		display: inline-flex;
		align-items: center;
		justify-content: space-between;
		gap: 6px;
		min-height: 36px;
		max-width: 8.5rem;
		padding: 4px 6px 4px 10px;
		border: 1px solid var(--pp-track);
		border-radius: 10px;
		background: var(--pp-surface);
		color: var(--pp-ink);
		font: 500 14px var(--pp-font-body);
		cursor: pointer;
	}
	.blend-btn.dark {
		height: 38px;
		border: 0;
		border-radius: 12px;
		background: #2a2a30;
		color: var(--pp-on-ink);
		font-weight: 600;
	}
	.name {
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.blend-btn svg {
		flex: none;
		width: 16px;
		height: 16px;
		fill: none;
		stroke: currentColor;
		stroke-width: 2;
		stroke-linecap: round;
		stroke-linejoin: round;
	}
	.blend-list {
		position: fixed;
		z-index: 1000;
		width: 200px;
		max-height: 248px;
		overflow-y: auto;
		overscroll-behavior: contain;
		scrollbar-width: thin;
		padding: 6px;
		border: 1px solid var(--pp-track);
		border-radius: 14px;
		background: var(--pp-surface);
		color: var(--pp-ink);
		box-shadow: 0 12px 32px rgba(0, 0, 0, 0.18);
		font: 500 14px var(--pp-font-body);
		outline: none;
	}
	.blend-list.up {
		transform: translateY(-100%);
	}
	.blend-list.dark {
		border-color: rgba(255, 255, 255, 0.08);
		background: #232328;
		color: var(--pp-on-ink);
	}
	.group {
		padding: 8px 8px 4px;
		font-size: 11px;
		font-weight: 700;
		letter-spacing: 0.04em;
		text-transform: uppercase;
		opacity: 0.55;
	}
	.opt {
		display: flex;
		align-items: center;
		justify-content: space-between;
		min-height: 30px;
		padding: 0 8px;
		border-radius: 8px;
		cursor: pointer;
	}
	.opt.lit {
		background: color-mix(in srgb, var(--pp-accent) 16%, transparent);
	}
	.opt[aria-selected='true'] {
		font-weight: 700;
	}
	.tick {
		color: var(--pp-accent-strong);
	}
	.dark .tick {
		color: var(--pp-yellow);
	}
</style>
