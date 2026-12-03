<script lang="ts">
	/**
	 * Image → Colours…: change the project's colour space. Convert keeps how the drawing
	 * looks (every frame's colours turned into the new space's numbers; from P3 to sRGB, the
	 * colours sRGB can't show are brought inside it), one undo step. Keep the numbers says
	 * the same numbers mean the new space's colours: the drawing looks more (or less)
	 * saturated.
	 */
	import { SPACES, spaceName, type ColourSpace } from '@krayumi/paint/colour-space';
	import { untrack } from 'svelte';

	let {
		space,
		onclose,
		onapply
	}: {
		/** the project's space now */
		space: ColourSpace;
		onclose: () => void;
		onapply: (to: ColourSpace, how: 'convert' | 'assign') => void;
	} = $props();

	// (the dialog opens for the space now; it closes before the space changes)
	let to = $state<ColourSpace>(untrack(() => (space === 'srgb' ? 'display-p3' : 'srgb')));
	let how = $state<'convert' | 'assign'>('convert');

	let el = $state<HTMLDialogElement>();
	$effect(() => {
		if (el && !el.open) el.showModal();
	});
</script>

<dialog
	bind:this={el}
	class="colour-space"
	aria-label="Colours"
	oncancel={(e) => {
		e.preventDefault();
		onclose();
	}}
>
	<h2>Colours</h2>
	<p>This project is in <b>{spaceName(space)}</b>.</p>
	<fieldset>
		<legend>Change it to</legend>
		{#each SPACES as sp (sp.id)}
			<label>
				<input type="radio" name="to" value={sp.id} bind:group={to} disabled={sp.id === space} />
				<span><b>{sp.name}</b> <small>{sp.note}</small></span>
			</label>
		{/each}
	</fieldset>
	<fieldset>
		<legend>How</legend>
		<label>
			<input type="radio" name="how" value="convert" bind:group={how} />
			<span>
				<b>Convert the colours</b>
				<small>
					The drawing looks the same; every frame's colours change to match.{to === 'srgb'
						? ' Colours sRGB can’t show become the nearest it can.'
						: ''} Undo takes it back.
				</small>
			</span>
		</label>
		<label>
			<input type="radio" name="how" value="assign" bind:group={how} />
			<span>
				<b>Keep the numbers</b>
				<small>
					The same numbers, read as {spaceName(to)}: the drawing looks {to === 'display-p3'
						? 'more'
						: 'less'} saturated. For a drawing made for the other space by mistake.
				</small>
			</span>
		</label>
	</fieldset>
	<div class="actions">
		<button type="button" onclick={onclose}>Cancel</button>
		<button type="button" class="go" disabled={to === space} onclick={() => onapply(to, how)}>
			Change to {spaceName(to)}
		</button>
	</div>
</dialog>

<style>
	.colour-space {
		width: min(460px, calc(100vw - 32px));
		padding: 20px;
		border: 0;
		border-radius: 20px;
		background: var(--pp-paper, #fffdf6);
		color: var(--pp-ink, #16161a);
		font: 14px var(--pp-font-body);
		box-shadow: 0 24px 60px rgba(0, 0, 0, 0.3);
	}
	.colour-space::backdrop {
		background: rgba(22, 22, 26, 0.4);
	}
	h2 {
		margin: 0 0 8px;
		font: 700 20px var(--pp-font-display);
	}
	p {
		margin: 0 0 12px;
	}
	fieldset {
		margin: 0 0 12px;
		padding: 0;
		border: 0;
		display: grid;
		gap: 8px;
	}
	legend {
		margin-bottom: 6px;
		font-weight: 700;
	}
	label {
		display: flex;
		gap: 10px;
		align-items: flex-start;
		cursor: pointer;
	}
	label small {
		display: block;
		opacity: 0.75;
	}
	.actions {
		display: flex;
		justify-content: flex-end;
		gap: 8px;
		margin-top: 16px;
	}
	button {
		min-width: 80px;
		padding: 8px 14px;
		border: 0;
		border-radius: 10px;
		background: var(--pp-surface-sunk);
		color: inherit;
		font: inherit;
		cursor: pointer;
	}
	button.go {
		background: var(--pp-ink, #16161a);
		color: var(--pp-on-ink);
	}
	button:disabled {
		opacity: 0.5;
		cursor: default;
	}
</style>
