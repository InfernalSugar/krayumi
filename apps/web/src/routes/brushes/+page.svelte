<script lang="ts">
	import Tile from '@krayumi/ui/Tile.svelte';
	import Button from '@krayumi/ui/Button.svelte';
	import { licenceById } from '#lib/community/brush-rules.js';
	import type { PageProps } from './$types';

	let { data }: PageProps = $props();
</script>

<svelte:head><title>Community brushes · Krayumi</title></svelte:head>

<div class="pp-page">
	<span class="pp-eyebrow">Made by the community, free to use</span>
	<h1>Community brushes</h1>
	<p class="row">
		<Button href="/brushes/upload">Share your brushes</Button>
		<a href="/brushes/library">My library</a>
		<a href="/community/rules">The rules</a>
	</p>
	{#if data.packs.length === 0}
		<p>No packs yet. Be the first to share one.</p>
	{:else}
		<div class="pp-bento">
			{#each data.packs as p (p.id)}
				<Tile href="/brushes/{p.id}">
					<h2>{p.name}</h2>
					<p class="muted">
						by {p.creator || 'a Krayumi artist'} · {p.brushes}
						{p.brushes === 1 ? 'brush' : 'brushes'}
					</p>
					<p class="licence">{licenceById(p.licence).name}</p>
					{#if p.tags.length}<p class="tags">{p.tags.join(' · ')}</p>{/if}
				</Tile>
			{/each}
		</div>
	{/if}
</div>

<style>
	.row {
		display: flex;
		gap: 16px;
		align-items: center;
		margin: 16px 0 var(--pp-gap);
	}
	h2 {
		margin: 0 0 4px;
		font-size: 22px;
	}
	.muted,
	.tags {
		color: var(--pp-muted);
		margin: 0;
		font-size: 14px;
	}
	.licence {
		margin: 8px 0 4px;
		font-weight: 600;
		font-size: 14px;
	}
</style>
