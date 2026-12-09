<script lang="ts">
	import { enhance } from '$app/forms';
	import Tile from '@krayumi/ui/Tile.svelte';
	import Button from '@krayumi/ui/Button.svelte';
	import { licenceById } from '#lib/community/brush-rules.js';
	import type { PageProps } from './$types';

	let { data, form }: PageProps = $props();
	const licence = $derived(licenceById(data.pack.licence));
	const REASONS: Record<string, string> = {
		stolen: 'It isn’t theirs (stolen)',
		'ai-made': 'Made by AI',
		spam: 'Spam or broken',
		sexual: 'Sexual or graphic',
		hate: 'Hateful',
		csam: 'Sexual content involving children',
		other: 'Something else against the rules'
	};
</script>

<svelte:head><title>{data.pack.name} · Community brushes · Krayumi</title></svelte:head>

<div class="pp-page">
	<span class="pp-eyebrow"><a href="/brushes">Community brushes</a></span>
	<h1>{data.pack.name}</h1>
	<p class="by">
		by {data.pack.creator || 'a Krayumi artist'} · {data.pack.brushes}
		{data.pack.brushes === 1 ? 'brush' : 'brushes'}
		{#if data.pack.status !== 'live'}· <b>hidden while it’s reviewed</b>{/if}
	</p>
	{#if data.signedIn && !data.pack.mine && data.pack.status === 'live'}
		<form method="POST" action="?/favourite" use:enhance class="fav">
			<input type="hidden" name="on" value={data.favourite ? '0' : '1'} />
			<Button type="submit" variant="outline">
				{data.favourite ? '★ In your library' : '☆ Add to my library'}
			</Button>
			<span class="small">Your library follows your account to the Krayumi app.</span>
		</form>
	{/if}
	<div class="pp-bento">
		<Tile span={2}>
			{#if data.pack.description}<p class="description">{data.pack.description}</p>{/if}
			{#if data.pack.tags.length}<p class="tags">{data.pack.tags.join(' · ')}</p>{/if}
			<ul class="brushes" aria-label="Brushes in this pack">
				{#each data.brushes as b, i (i)}
					<li>
						{#if b.preview}<img
								class="stroke"
								src={b.preview}
								alt="A stroke drawn with {b.name}"
								width="80"
								height="80"
								loading="lazy"
							/>{:else if b.tip}<img
								class="tip"
								src={b.tip}
								alt=""
								width="80"
								height="80"
								loading="lazy"
							/>{:else}<span class="no-tip"></span>{/if}
						<span>{b.name}</span>
					</li>
				{/each}
			</ul>
		</Tile>
		<Tile span={2} tone="yellow">
			<h2>{licence.name}</h2>
			<p>{licence.short}</p>
			<ul class="plain">
				{#each licence.allows as a (a)}<li>✓ {a}</li>{/each}
				{#each licence.forbids as f (f)}<li>✗ {f}</li>{/each}
			</ul>
			{#if data.pack.donate_url}
				<p>
					<a
						class="donate"
						href={data.pack.donate_url}
						rel="noopener noreferrer nofollow"
						target="_blank"
					>
						Donate to {data.pack.creator || 'the creator'}
					</a>
				</p>
				<p class="small">Goes straight to their PayPal. Krayumi takes nothing.</p>
			{/if}
			<p class="small">The brushes come to the Krayumi app soon.</p>
		</Tile>
		{#if data.pack.mine}
			<Tile span={2}>
				<h2>Remove this pack</h2>
				<p>
					It goes from the website and from everyone’s library, for good. Their Krayumi app drops it
					on its next sync and tells them you removed it.
				</p>
				<form method="POST" action="?/remove" use:enhance class="report">
					{#if form?.removeMessage}<p class="error" role="alert">{form.removeMessage}</p>{/if}
					<label class="inline">
						<input type="checkbox" name="sure" /> Yes, remove it for everyone
					</label>
					<Button type="submit" variant="outline">Remove this pack</Button>
				</form>
			</Tile>
		{/if}
		{#if !data.pack.mine}
			<Tile span={2}>
				<h2>Something wrong?</h2>
				{#if form?.reported}
					<p role="status">Thanks: your report is in. We’ll look at it.</p>
				{:else if data.signedIn}
					<!-- (no reload after reporting: a report can hide the pack, and the reporter should see
						their thanks, not "not found") -->
					<form
						method="POST"
						action="?/report"
						use:enhance={() =>
							({ update }) =>
								update({ invalidateAll: false })}
						class="report"
					>
						{#if form?.message}<p class="error" role="alert">{form.message}</p>{/if}
						<label>
							What’s wrong?
							<select name="reason" required>
								<option value="">Choose…</option>
								{#each data.reasons as r (r)}<option value={r}>{REASONS[r]}</option>{/each}
							</select>
						</label>
						<Button type="submit" variant="outline">Report this pack</Button>
					</form>
					<p class="small">
						Is this your work? <a href="/community/takedown">Send a takedown request</a>.
					</p>
				{:else}
					<p><a href="/login?next=/brushes/{data.pack.id}">Sign in</a> to report this pack.</p>
				{/if}
			</Tile>
		{/if}
	</div>
</div>

<style>
	.by,
	.tags,
	.small {
		color: var(--pp-muted);
		font-size: 14px;
	}
	.fav {
		display: flex;
		align-items: center;
		gap: 12px;
		margin: 0 0 var(--pp-gap);
	}
	.description {
		white-space: pre-line;
	}
	.brushes {
		list-style: none;
		padding: 0;
		margin: 0;
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(120px, 1fr));
		gap: 12px;
	}
	.brushes li {
		display: flex;
		flex-direction: column;
		align-items: center;
		gap: 6px;
		text-align: center;
		font-size: 14px;
	}
	/* (tips are stored white-on-black: white paints; shown as ink on paper; a stroke
	   picture is ink on paper already) */
	.brushes img.tip {
		filter: invert(1);
	}
	.brushes img,
	.no-tip {
		width: 80px;
		height: 80px;
		object-fit: contain;
		background: #fff;
		border-radius: 12px;
		border: 2px solid var(--pp-track);
	}
	.donate {
		display: inline-flex;
		align-items: center;
		min-height: 48px;
		padding: 0 22px;
		border-radius: 16px;
		background: var(--pp-ink);
		color: #fff;
		font-weight: 700;
		text-decoration: none;
	}
	.plain {
		list-style: none;
		padding: 0;
	}
	.report {
		display: flex;
		gap: 12px;
		align-items: flex-end;
		flex-wrap: wrap;
	}
	.report label {
		display: flex;
		flex-direction: column;
		gap: 6px;
		font-weight: 600;
		font-size: 14px;
	}
	select {
		padding: 10px 12px;
		border: 2px solid var(--pp-track);
		border-radius: 12px;
		font: 500 15px var(--pp-font-body);
	}
	.inline {
		flex-direction: row !important;
		align-items: center;
		font-weight: 400 !important;
	}
	.error {
		color: var(--pp-accent-ink);
		font-weight: 600;
	}
</style>
