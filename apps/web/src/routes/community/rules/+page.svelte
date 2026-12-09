<script lang="ts">
	import Tile from '@krayumi/ui/Tile.svelte';
	import { BANNED, BRUSH_LICENCES, LADDER } from '#lib/community/brush-rules.js';
</script>

<svelte:head><title>Community brush rules · Krayumi</title></svelte:head>

<div class="pp-page">
	<span class="pp-eyebrow">Plain-language rules</span>
	<h1>Community brush rules</h1>
	<div class="pp-bento">
		<Tile span={2} tone="yellow">
			<h2 id="ownership">Your brushes are yours</h2>
			<ul>
				<li>
					<b>You own 100% of the brushes you upload.</b> Krayumi owns none of them and never claims them.
				</li>
				<li>
					By uploading, you let Krayumi <b>
						store your brushes and give them to the people who download them
					</b>, under the licence you choose. That's all. It's not exclusive: you can sell or share
					them anywhere else too.
				</li>
				<li>
					This permission ends when you delete a brush. <b>Only you can remove your brushes</b>
					(Krayumi also removes brushes that break these rules or the law). A removed brush also leaves
					the libraries of everyone who saved it.
				</li>
				<li>
					Uploading is free. Each brush can have a <b>Donate</b> button that goes straight to your PayPal:
					Krayumi never touches the money and takes nothing.
				</li>
			</ul>
		</Tile>

		<Tile span={2}>
			<h2 id="licences">The licence you choose</h2>
			<p>When you upload, you pick what people may do with your brushes:</p>
			<div class="licences">
				{#each BRUSH_LICENCES as l (l.id)}
					<section class="licence" aria-label={l.name}>
						<h3>{l.name}</h3>
						<p>{l.short}</p>
						<ul class="allows">
							{#each l.allows as a (a)}<li>✓ {a}</li>{/each}
						</ul>
						{#if l.forbids.length}
							<ul class="forbids">
								{#each l.forbids as f (f)}<li>✗ {f}</li>{/each}
							</ul>
						{/if}
					</section>
				{/each}
			</div>
		</Tile>

		<Tile span={2} tone="lilac">
			<h2 id="banned">What you can't upload</h2>
			<ul>
				{#each BANNED as b (b.id)}
					<li><b>{b.what}.</b> {b.detail}</li>
				{/each}
			</ul>
		</Tile>

		<Tile span={2}>
			<h2 id="strikes">If you break the rules</h2>
			<p>
				The brush is taken down and your account gets a strike. Sexual or hateful content counts as
				two. Strikes stop counting after a year.
			</p>
			<ol class="ladder">
				{#each LADDER as r (r.points)}
					<li><b>{r.points} {r.points === 1 ? 'strike' : 'strikes'}:</b> {r.says}</li>
				{/each}
			</ol>
			<p>
				<b>Any sexual content involving children closes the account at once</b>, for good, and is
				reported to the authorities.
			</p>
		</Tile>

		<Tile span={2} tone="yellow">
			<h2 id="takedown">Is your work here without permission?</h2>
			<p>
				If someone uploaded your brushes, or brushes you hold the rights to, ask us to take them
				down. We'll remove them and strike the account that uploaded them.
			</p>
			<p><a href="/community/takedown"><b>Send a takedown request →</b></a></p>
		</Tile>

		<Tile span={2}>
			<h2 id="checks">How every upload is checked</h2>
			<ul>
				<li>Only brush files are accepted, and we turn each one into Krayumi's own format.</li>
				<li>Files are scanned for viruses, and every picture is checked for illegal content.</li>
				<li>A new account's first few uploads are looked at by a person before they go public.</li>
				<li>Anyone can report a brush; three reports hide it until it's reviewed.</li>
			</ul>
		</Tile>
	</div>
</div>

<style>
	.licences {
		display: grid;
		grid-template-columns: repeat(auto-fit, minmax(220px, 1fr));
		gap: 16px;
	}
	.licence {
		padding: 16px;
		border: 2px solid var(--pp-track);
		border-radius: 18px;
	}
	.licence h3 {
		margin: 0 0 4px;
	}
	.licence ul {
		list-style: none;
		padding: 0;
		margin: 8px 0 0;
		display: flex;
		flex-direction: column;
		gap: 4px;
	}
	.forbids {
		color: var(--pp-accent-ink);
	}
	.ladder {
		display: flex;
		flex-direction: column;
		gap: 6px;
	}
</style>
