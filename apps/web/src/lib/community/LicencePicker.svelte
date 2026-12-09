<!--
  The licence a creator gives downloaders, picked on the upload form (S21-T01). Nothing is
  preset: the creator has to choose. Submits as the form field `licence`.
-->
<script lang="ts">
	import { BRUSH_LICENCES, type BrushLicence } from './brush-rules';

	let { value = $bindable(), name = 'licence' }: { value?: BrushLicence; name?: string } = $props();
</script>

<fieldset class="licences">
	<legend>What may people do with your brushes?</legend>
	{#each BRUSH_LICENCES as l (l.id)}
		<label class="choice" class:on={value === l.id}>
			<input type="radio" {name} value={l.id} bind:group={value} required />
			<span class="text">
				<b>{l.name}</b>
				<span>{l.short}</span>
			</span>
		</label>
	{/each}
	<p class="note">
		You keep every right to your brushes; Krayumi only hosts them until you delete them. Read the <a
			href="/community/rules"
			target="_blank"
		>
			community brush rules
		</a>.
	</p>
</fieldset>

<style>
	.licences {
		border: 0;
		margin: 0;
		padding: 0;
		display: flex;
		flex-direction: column;
		gap: 8px;
	}
	legend {
		font-weight: 700;
		margin-bottom: 6px;
	}
	.choice {
		display: flex;
		flex-direction: row;
		align-items: flex-start;
		gap: 12px;
		padding: 12px 14px;
		border: 2px solid var(--pp-track);
		border-radius: 14px;
		cursor: pointer;
	}
	.choice.on {
		border-color: var(--pp-ink);
	}
	.text {
		display: flex;
		flex-direction: column;
		gap: 2px;
		font-weight: 400;
	}
	.note {
		margin: 4px 0 0;
		font-size: 14px;
		color: var(--pp-muted);
	}
</style>
