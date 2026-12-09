<script lang="ts">
	import { enhance } from '$app/forms';
	import AuthCard from '#lib/ui/AuthCard.svelte';
	import Button from '@krayumi/ui/Button.svelte';
	import type { PageProps } from './$types';

	let { data, form }: PageProps = $props();
</script>

<svelte:head><title>Link the Krayumi app · Krayumi</title></svelte:head>

<AuthCard eyebrow="Your account" title="Link the Krayumi app">
	{#if form?.linked || data.link?.approved}
		<p class="ok" role="status">Linked. Go back to the app: your brushes are on their way.</p>
	{:else if data.link}
		<p>
			<b>{data.link.name}</b> wants to use your account, to bring your brushes and favourites to it.
			Code: <code>{data.code}</code>
		</p>
		<p class="small">
			Only link it if you just pressed “Link account” in your own Krayumi app and it shows this
			code. You can unlink it any time on your account page.
		</p>
		{#if form?.message}<p class="error" role="alert">{form.message}</p>{/if}
		<form method="POST" use:enhance>
			<Button type="submit">Link this app</Button>
		</form>
	{:else}
		<p class="error" role="alert">This code has run out or isn’t right. Start again in the app.</p>
	{/if}
</AuthCard>

<style>
	.ok {
		font-weight: 700;
	}
</style>
