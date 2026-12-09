<script lang="ts">
	import { enhance } from '$app/forms';
	import { goto } from '$app/navigation';
	import { startAuthentication } from '@simplewebauthn/browser';
	import AuthCard from '#lib/ui/AuthCard.svelte';
	import Button from '@krayumi/ui/Button.svelte';
	import type { PageProps } from './$types';

	let { data, form }: PageProps = $props();
	let passkeyBusy = $state(false);
	let passkeyMessage = $state('');
	let passkeyGone = $state(false);

	async function post(body: object) {
		const res = await fetch('/login/two-factor/passkey', {
			method: 'POST',
			headers: { 'content-type': 'application/json' },
			body: JSON.stringify(body)
		});
		const out = await res.json().catch(() => ({}));
		if (out.gone) passkeyGone = true;
		if (!res.ok) throw new Error(out.message ?? 'That passkey didn’t work.');
		return out;
	}

	async function usePasskey() {
		passkeyBusy = true;
		passkeyMessage = '';
		try {
			const { options } = await post({ step: 'options' });
			const response = await startAuthentication({ optionsJSON: options });
			const { next } = await post({ step: 'finish', response });
			await goto(next, { invalidateAll: true });
		} catch (e) {
			const err = e as Error;
			passkeyMessage =
				err.name === 'NotAllowedError'
					? 'The passkey wasn’t used. Try again, or type a code.'
					: err.message;
		} finally {
			passkeyBusy = false;
		}
	}
</script>

<svelte:head><title>Two-step sign-in · Krayumi</title></svelte:head>

<AuthCard eyebrow="Sign in" title="One more step">
	<p>Type the 6-digit code from your authenticator app, or one of your recovery codes.</p>
	{#if form?.message}<p class="error" role="alert">{form.message}</p>{/if}
	{#if passkeyMessage}<p class="error" role="alert">{passkeyMessage}</p>{/if}
	{#if (form && 'gone' in form && form.gone) || passkeyGone}
		<p><a href="/login">Sign in again</a></p>
	{:else}
		<form method="POST" use:enhance>
			<label>
				Code<input
					name="code"
					inputmode="numeric"
					autocomplete="one-time-code"
					maxlength="11"
					required
				/>
			</label>
			<Button type="submit">Sign in</Button>
		</form>
		{#if data.passkeys}
			<p class="or">or</p>
			<Button variant="outline" onclick={usePasskey} disabled={passkeyBusy}>
				{passkeyBusy ? 'Waiting for your passkey…' : 'Use a passkey'}
			</Button>
		{/if}
	{/if}
</AuthCard>

<style>
	.or {
		margin: 0.5rem 0;
		color: var(--pp-muted, #666);
	}
</style>
