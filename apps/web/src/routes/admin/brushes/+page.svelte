<script lang="ts">
	import { enhance } from '$app/forms';
	import Tile from '@krayumi/ui/Tile.svelte';
	import Button from '@krayumi/ui/Button.svelte';
	import { licenceById } from '#lib/community/brush-rules.js';
	import type { PageProps } from './$types';

	let { data, form }: PageProps = $props();
	const when = (ms: number) => new Date(ms).toISOString().slice(0, 16).replace('T', ' ');
</script>

<svelte:head><title>Brush review · Krayumi</title></svelte:head>

<div class="pp-page">
	<span class="pp-eyebrow">Owner only</span>
	<h1>Brush review</h1>
	{#if form?.done}<p class="ok" role="status">{form.done}</p>{/if}
	{#if form?.message}<p class="error" role="alert">{form.message}</p>{/if}

	<div class="pp-bento">
		<Tile span={2} tone="lilac">
			<h2>Activity</h2>
			<ul class="plain" aria-label="Upload activity">
				<li>
					Last hour: <b>{data.volume.hour.tries}</b> upload tries, {data.volume.hour.accepted} accepted
				</li>
				<li>
					Last 24 hours: <b>{data.volume.day.tries}</b> tries, {data.volume.day.accepted} accepted
				</li>
			</ul>
			{#if data.volume.busiest.length}
				<h3>Busiest accounts (24 hours)</h3>
				<ul class="plain" aria-label="Busiest accounts">
					{#each data.volume.busiest as b (b.user_id)}
						<li>{b.email ?? b.user_id}: {b.tries} tries</li>
					{/each}
				</ul>
			{/if}
			<p class="muted">
				You’re told at once when uploads spike (BRUSH_ALARM_SITE_PER_HOUR,
				BRUSH_ALARM_ACCOUNT_PER_HOUR). To pause uploads: node apps/web/scripts/brush-uploads.mjs
				pause
			</p>
		</Tile>

		<Tile span={2}>
			<h2>Waiting for review ({data.held.length + data.more})</h2>
			<p class="muted">
				Previews are blurred on the server: shapes show, detail doesn’t. Never try to see the clear
				pictures; anything that might be child abuse: refuse it as “Any sexual content involving
				children” and follow deploy/csam/README.md.
			</p>
			{#each data.held as h (h.id)}
				<section class="item" aria-label="Upload {h.details?.name ?? h.filename}">
					<h3>{h.details?.name ?? '(no details yet)'} <span class="muted">· {h.filename}</span></h3>
					<p class="muted">
						{h.reason === 'nsfw guard'
							? 'Flagged by the safety check'
							: 'A new account’s first packs'}
						· {h.creator || '(no name)'} &lt;{h.email ?? '?'}&gt; · {when(h.created_at)}
						{#if h.details}· {licenceById(h.details.licence).name}{/if}
					</p>
					{#if h.details?.description}<p>{h.details.description}</p>{/if}
					<div class="previews">
						{#each h.previews as src, i (i)}<img {src} alt="Blurred preview {i + 1}" />{/each}
					</div>
					<div class="row">
						{#if h.details}
							<form method="POST" action="?/approve" use:enhance>
								<input type="hidden" name="id" value={h.id} />
								<Button type="submit">Approve and publish</Button>
							</form>
						{/if}
						<form method="POST" action="?/refuse" use:enhance class="row">
							<input type="hidden" name="id" value={h.id} />
							<select name="rule" aria-label="Rule broken">
								<option value="">No rule broken (no strike)</option>
								{#each data.rules as r (r.id)}<option value={r.id}>{r.what}</option>{/each}
							</select>
							<Button type="submit" variant="outline">Refuse</Button>
						</form>
					</div>
				</section>
			{:else}
				<p>Nothing waiting.</p>
			{/each}
			{#if data.more}<p class="muted">… and {data.more} more after these.</p>{/if}
		</Tile>

		<Tile span={2}>
			<h2>Reported packs ({data.reported.length})</h2>
			{#each data.reported as p (p.id)}
				<section class="item" aria-label="Reported {p.name}">
					<h3><a href="/brushes/{p.id}">{p.name}</a></h3>
					<p class="muted">
						{p.reports}
						{p.reports === 1 ? 'report' : 'reports'} ({p.reasons}) · {p.status === 'hidden'
							? 'hidden'
							: 'still shown'} · {p.creator || '(no name)'} &lt;{p.email ?? '?'}&gt;
					</p>
					<div class="row">
						<form method="POST" action="?/restore" use:enhance>
							<input type="hidden" name="id" value={p.id} />
							<Button type="submit" variant="outline">Nothing wrong: show it</Button>
						</form>
						<form method="POST" action="?/takedown" use:enhance class="row">
							<input type="hidden" name="id" value={p.id} />
							<select name="rule" aria-label="Rule broken" required>
								{#each data.rules as r (r.id)}<option value={r.id}>{r.what}</option>{/each}
							</select>
							<Button type="submit">Take it down</Button>
						</form>
					</div>
				</section>
			{:else}
				<p>No reports.</p>
			{/each}
		</Tile>

		<Tile span={2}>
			<h2>Moderation log</h2>
			<table aria-label="Moderation log">
				<thead><tr><th>When (UTC)</th><th>Who</th><th>What</th><th>To</th><th>Why</th></tr></thead>
				<tbody>
					{#each data.log as l (l.id)}
						<tr>
							<td>{when(l.at)}</td>
							<td>{l.actor}</td>
							<td>{l.action}</td>
							<td>{l.target}</td>
							<td>{l.reason}</td>
						</tr>
					{:else}
						<tr><td colspan="5">Nothing yet.</td></tr>
					{/each}
				</tbody>
			</table>
		</Tile>

		<Tile span={2}>
			<h2>Takedown requests ({data.takedowns.length})</h2>
			{#each data.takedowns as t (t.id)}
				<section class="item" aria-label="Takedown request from {t.name}">
					<h3>{t.brush}</h3>
					<p class="muted">
						{t.name} &lt;{t.email}&gt; ({t.role === 'owner' ? 'the owner' : 'for the owner'}) ·
						{when(t.created_at)}
					</p>
					<p>Original: {t.original}</p>
					{#if t.details}<p>{t.details}</p>{/if}
					<div class="row">
						<form method="POST" action="?/closeTakedown" use:enhance>
							<input type="hidden" name="id" value={t.id} />
							<input type="hidden" name="outcome" value="removed" />
							<Button type="submit">Done: the brush is down</Button>
						</form>
						<form method="POST" action="?/closeTakedown" use:enhance>
							<input type="hidden" name="id" value={t.id} />
							<input type="hidden" name="outcome" value="rejected" />
							<Button type="submit" variant="outline">Turn it down</Button>
						</form>
					</div>
				</section>
			{:else}
				<p>No open requests.</p>
			{/each}
		</Tile>
	</div>
</div>

<style>
	.plain {
		list-style: none;
		padding: 0;
	}
	table {
		width: 100%;
		border-collapse: collapse;
		font-size: 13px;
	}
	th,
	td {
		text-align: left;
		padding: 6px 8px;
		border-bottom: 1px solid var(--pp-track);
		vertical-align: top;
		overflow-wrap: anywhere;
	}
	.item {
		border-top: 2px solid var(--pp-track);
		padding: 12px 0;
	}
	h3 {
		margin: 0 0 4px;
	}
	.muted {
		color: var(--pp-muted);
		font-size: 14px;
	}
	.previews {
		display: flex;
		flex-wrap: wrap;
		gap: 8px;
		margin: 8px 0;
	}
	.previews img {
		max-width: 120px;
		max-height: 120px;
		border-radius: 8px;
	}
	.row {
		display: flex;
		flex-wrap: wrap;
		gap: 10px;
		align-items: center;
	}
	select {
		padding: 10px 12px;
		border: 2px solid var(--pp-track);
		border-radius: 12px;
		font: 500 15px var(--pp-font-body);
	}
	.ok {
		font-weight: 700;
	}
	.error {
		color: var(--pp-accent-ink);
		font-weight: 700;
	}
</style>
