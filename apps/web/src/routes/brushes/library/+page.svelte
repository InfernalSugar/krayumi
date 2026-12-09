<script lang="ts">
	import { page } from '$app/state';
	import Tile from '@krayumi/ui/Tile.svelte';
	import type { PageProps } from './$types';

	let { data }: PageProps = $props();
</script>

<svelte:head><title>My brush library · Krayumi</title></svelte:head>

<div class="pp-page">
	<span class="pp-eyebrow"><a href="/brushes">Community brushes</a></span>
	<h1>My library</h1>
	{#if page.url.searchParams.has('removed')}<p class="ok" role="status">
			Your pack is removed.
		</p>{/if}
	<p class="muted">
		Your packs and your favourites. They follow your account: link the Krayumi app to have them
		there too.
	</p>
	<div class="pp-bento">
		<Tile span={2}>
			<h2>Shared by me ({data.published.length})</h2>
			<ul aria-label="Shared by me">
				{#each data.published as p (p.id)}
					<li>
						<a href="/brushes/{p.id}">{p.name}</a> · {p.brushes}
						{p.brushes === 1 ? 'brush' : 'brushes'}
						{#if p.status !== 'live'}· <b>hidden while it’s reviewed</b>{/if}
					</li>
				{:else}
					<li><a href="/brushes/upload">Share your first pack</a></li>
				{/each}
			</ul>
		</Tile>
		<Tile span={2}>
			<h2>Favourites ({data.favourites.length})</h2>
			<ul aria-label="Favourites">
				{#each data.favourites as p (p.id)}
					<li><a href="/brushes/{p.id}">{p.name}</a> by {p.creator}</li>
				{:else}
					<li>None yet: press “Add to my library” on a pack you like.</li>
				{/each}
			</ul>
		</Tile>
	</div>
</div>

<style>
	.muted {
		color: var(--pp-muted);
	}
	ul {
		padding-left: 20px;
		display: flex;
		flex-direction: column;
		gap: 6px;
	}
</style>
