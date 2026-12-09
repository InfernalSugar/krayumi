<script lang="ts">
	import { enhance } from '$app/forms';
	import AuthCard from '#lib/ui/AuthCard.svelte';
	import Button from '@krayumi/ui/Button.svelte';
	import type { PageProps } from './$types';

	let { form }: PageProps = $props();
	const v = $derived((form && 'values' in form ? form.values : {}) as Record<string, string>);
	let busy = $state(false);
</script>

<svelte:head><title>Takedown request · Krayumi</title></svelte:head>

<AuthCard eyebrow="Community brushes" title="Takedown request">
	{#if form && 'sent' in form && form.sent}
		<p class="sent" role="status">
			<b>Thanks: your request is in.</b> We'll look at it and reply to the email you gave. Your
			reference: <code>{form.id}</code>
		</p>
	{:else}
		<form
			method="POST"
			use:enhance={() => {
				busy = true;
				return async ({ update }) => {
					await update({ reset: false });
					busy = false;
				};
			}}
		>
			{#if form && 'message' in form && form.message}
				<p class="error" role="alert">{form.message}</p>
			{/if}
			<label>
				Your full name<input
					name="name"
					autocomplete="name"
					required
					maxlength="120"
					value={v.name ?? ''}
				/>
			</label>
			<label>
				Email<input name="email" type="email" autocomplete="email" required value={v.email ?? ''} />
			</label>
			<fieldset class="roles">
				<legend>You are</legend>
				<label class="inline">
					<input type="radio" name="role" value="owner" required checked={v.role === 'owner'} /> the owner
					of the work
				</label>
				<label class="inline">
					<input type="radio" name="role" value="agent" checked={v.role === 'agent'} /> acting for the
					owner
				</label>
			</fieldset>
			<label>
				Which brush or pack on Krayumi? (a link or its name)
				<input name="brush" required maxlength="500" value={v.brush ?? ''} />
			</label>
			<label>
				Where is your original? (a link, or describe it)
				<input name="original" required maxlength="500" value={v.original ?? ''} />
			</label>
			<label>
				Anything else we should know (optional)
				<textarea name="details" rows="4" maxlength="4000">{v.details ?? ''}</textarea>
			</label>
			<label class="inline">
				<input type="checkbox" name="good_faith" required /> I believe in good faith that this use isn't
				allowed by the owner or the law.
			</label>
			<label class="inline">
				<input type="checkbox" name="accurate" required /> What I've written is accurate, and I own the
				work or may act for its owner.
			</label>
			<label>
				Signature: type your full name again
				<input name="signature" required maxlength="120" value={v.signature ?? ''} />
			</label>
			<Button type="submit" disabled={busy}>{busy ? 'Sending…' : 'Send request'}</Button>
		</form>
	{/if}
	<p class="small">
		Only Krayumi sees this request; your name and email aren't shown to the uploader. ·
		<a href="/community/rules">Community brush rules</a>
	</p>

	{#snippet aside()}
		<span class="pp-eyebrow" style="color: var(--pp-lilac-ink)">What happens next</span>
		<ul class="next">
			<li>We check the brush against your original.</li>
			<li>If it's yours, the brush comes down and the uploader gets a strike.</li>
			<li>We reply to the email you gave either way.</li>
		</ul>
	{/snippet}
</AuthCard>

<style>
	.roles {
		border: 0;
		margin: 0;
		padding: 0;
		display: flex;
		flex-direction: column;
		gap: 6px;
	}
	legend {
		font-weight: 600;
		font-size: 14px;
		margin-bottom: 4px;
	}
	.inline {
		flex-direction: row !important;
		align-items: flex-start;
		gap: 10px !important;
		font-weight: 400 !important;
	}
	textarea {
		padding: 14px 16px;
		border: 2px solid var(--pp-track);
		border-radius: 14px;
		font: 500 16px var(--pp-font-body);
		background: var(--pp-ground);
		resize: vertical;
	}
	.sent {
		margin: 0;
		padding: 14px;
		border-radius: 12px;
		background: var(--pp-yellow, #ffd84d);
	}
	.next {
		margin: 0;
		padding-left: 20px;
		display: flex;
		flex-direction: column;
		gap: 10px;
		font-size: 17px;
		line-height: 1.45;
	}
</style>
