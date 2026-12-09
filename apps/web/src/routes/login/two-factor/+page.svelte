<script lang="ts">
	import { enhance } from '$app/forms';
	import AuthCard from '#lib/ui/AuthCard.svelte';
	import Button from '@krayumi/ui/Button.svelte';
	import type { PageProps } from './$types';

	let { form }: PageProps = $props();
</script>

<svelte:head><title>Two-step sign-in · Krayumi</title></svelte:head>

<AuthCard eyebrow="Sign in" title="One more step">
	<p>Type the 6-digit code from your authenticator app, or one of your recovery codes.</p>
	{#if form?.message}<p class="error" role="alert">{form.message}</p>{/if}
	{#if form && 'gone' in form && form.gone}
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
	{/if}
</AuthCard>
