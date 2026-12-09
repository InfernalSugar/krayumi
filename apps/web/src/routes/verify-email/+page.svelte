<script lang="ts">
	import AuthCard from '#lib/ui/AuthCard.svelte';
	import type { PageProps } from './$types';

	let { data }: PageProps = $props();
</script>

<svelte:head><title>Confirm your email · Krayumi</title></svelte:head>

<AuthCard eyebrow="Your account" title="Confirm your email">
	{#if data.changedTo}
		<p class="ok" role="status">
			Done: your account’s email is now <b>{data.changedTo}</b>. Sign in with it from now on.
		</p>
		<p><a href="/account">Back to your account</a></p>
	{:else if data.verified}
		<p class="ok" role="status">Thanks: your email is confirmed.</p>
		<p><a href="/account">Back to your account</a></p>
	{:else}
		<p class="error" role="alert">
			This link isn’t right or has run out (or, for a new email, another account took it meanwhile).
			Send a new one from your <a href="/account">account page</a>.
		</p>
	{/if}
</AuthCard>
