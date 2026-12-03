<script lang="ts">
	/** Actions: record the filters and adjustments applied, then play an action back. */
	import type { ActionStep, SavedAction } from '@krayumi/paint/actions';

	let {
		actions,
		recording,
		onrecord,
		onstop,
		onplay,
		oneach,
		ondelete,
		onclose
	}: {
		actions: SavedAction[];
		recording: ActionStep[] | null;
		onrecord: () => void;
		onstop: () => void;
		onplay: (i: number) => void;
		oneach: (i: number) => void;
		ondelete: (i: number) => void;
		onclose: () => void;
	} = $props();
	const steps = (n: number) => `${n} step${n === 1 ? '' : 's'}`;
</script>

<div class="actions" role="dialog" aria-label="Actions">
	<h3>Actions</h3>
	<p>
		{recording
			? `Recording: ${steps(recording.length)} so far`
			: 'Record the filters and adjustments you apply, then play them back.'}
	</p>
	<div class="row">
		{#if recording}
			<button type="button" class="chip primary" onclick={onstop}>Stop and keep</button>
		{:else}
			<button type="button" class="chip primary" onclick={onrecord}>Record</button>
		{/if}
		<button type="button" class="chip" onclick={onclose}>Close</button>
	</div>
	{#each actions as a, i (i)}
		<div class="action" role="group" aria-label={a.name}>
			<b>{a.name} · {steps(a.steps.length)}</b>
			<div class="row">
				<button type="button" class="chip" onclick={() => onplay(i)}>Play</button>
				<button type="button" class="chip" onclick={() => oneach(i)}>On every drawing</button>
				<button type="button" class="chip" onclick={() => ondelete(i)}>Delete</button>
			</div>
		</div>
	{/each}
</div>

<style>
	.actions {
		position: absolute;
		right: 16px;
		top: 70px;
		z-index: 20;
		width: 320px;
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
		flex-wrap: wrap;
		gap: 6px;
	}
	.action {
		display: flex;
		flex-direction: column;
		gap: 4px;
	}
	.chip {
		border: 0;
		border-radius: 10px;
		padding: 6px 10px;
		background: #ecebe6;
		font: 600 13px var(--pp-font-body, sans-serif);
		cursor: pointer;
	}
	.primary {
		background: var(--pp-accent, #e8492f);
		color: #fff;
	}
</style>
