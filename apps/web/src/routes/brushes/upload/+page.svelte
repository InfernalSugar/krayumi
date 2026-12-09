<script lang="ts">
	import Tile from '@krayumi/ui/Tile.svelte';
	import Button from '@krayumi/ui/Button.svelte';
	import LicencePicker from '#lib/community/LicencePicker.svelte';
	import type { BrushLicence } from '#lib/community/brush-rules.js';
	import type { PageProps } from './$types';

	let { data }: PageProps = $props();

	type Step = 'file' | 'checking' | 'details' | 'sending' | 'done';
	let step = $state<Step>('file');
	let file = $state<File | null>(null);
	let uploadId = $state('');
	let found = $state<string[]>([]);
	let error = $state('');
	let outcome = $state<{ status: 'published' | 'review'; packId?: string } | null>(null);
	let name = $state('');
	let description = $state('');
	let tags = $state('');
	let licence = $state<BrushLicence | undefined>();

	async function send(e: SubmitEvent) {
		e.preventDefault();
		if (!file) return;
		error = '';
		step = 'checking';
		const r = await fetch(`/api/community/brushes/upload?name=${encodeURIComponent(file.name)}`, {
			method: 'POST',
			headers: { 'content-type': 'application/octet-stream' },
			body: file
		});
		const a = await r.json().catch(() => ({ message: `The upload failed (${r.status}).` }));
		if (!r.ok || !a.ok) {
			error = a.message ?? `The upload failed (${r.status}).`;
			step = 'file';
			return;
		}
		uploadId = a.id;
		found = a.names;
		name = file.name.replace(/\.[^.]+$/, '').slice(0, 60);
		step = 'details';
	}

	async function publish(e: SubmitEvent) {
		e.preventDefault();
		error = '';
		step = 'sending';
		const r = await fetch(`/api/community/brushes/uploads/${uploadId}/details`, {
			method: 'POST',
			headers: { 'content-type': 'application/json' },
			body: JSON.stringify({ name, description, tags: tags.split(','), licence })
		});
		const a = await r.json().catch(() => ({ message: `That didn’t work (${r.status}).` }));
		if (!r.ok || !a.ok) {
			error = a.message ?? `That didn’t work (${r.status}).`;
			step = 'details';
			return;
		}
		outcome = a;
		step = 'done';
	}
</script>

<svelte:head><title>Share brushes · Krayumi</title></svelte:head>

<div class="pp-page">
	<span class="pp-eyebrow">Community brushes</span>
	<h1>Share your brushes</h1>
	<div class="pp-bento">
		<Tile span={2}>
			{#if error}<p class="error" role="alert">{error}</p>{/if}

			{#if data.needs.email || data.needs.twoFactor}
				<h2>First, keep your account safe</h2>
				<ul>
					{#if data.needs.email}<li>
							<b>Confirm your email</b>: open the link we sent (your account page sends it again).
						</li>{/if}
					{#if data.needs.twoFactor}<li>
							<b>Turn on two-step sign-in</b>: a code from your phone as well as your password.
						</li>{/if}
				</ul>
				<p>
					Sharing brushes needs both: your packs and your Donate link are worth stealing.
					<a href="/account">Go to your account page</a>
				</p>
			{:else if step === 'file' || step === 'checking'}
				<form onsubmit={send}>
					<label class="field">
						Brush file
						<input
							type="file"
							accept=".myb,.krayumibrushes,.abr,.brush,.brushset,.bundle,.kpp,.gbr,.vbr,.png,.jpg,.jpeg,.webp"
							onchange={(e) => (file = (e.currentTarget as HTMLInputElement).files?.[0] ?? null)}
							required
							disabled={step === 'checking'}
						/>
					</label>
					<p class="muted">
						Krayumi, MyPaint, Photoshop, Procreate, Krita or GIMP brushes, or a picture to use as a
						tip. Every file is checked for viruses and against the
						<a href="/community/rules">community rules</a>, then turned into Krayumi’s own format.
					</p>
					<Button type="submit" disabled={!file || step === 'checking'}>
						{step === 'checking' ? 'Checking…' : 'Check my file'}
					</Button>
				</form>
			{:else if step === 'details' || step === 'sending'}
				<p class="ok" role="status">
					Your file passed its checks: {found.length}
					{found.length === 1 ? 'brush' : 'brushes'} found.
				</p>
				<ul class="found">
					{#each found.slice(0, 12) as n, i (i)}<li>{n}</li>{/each}
					{#if found.length > 12}<li>… and {found.length - 12} more</li>{/if}
				</ul>
				<form onsubmit={publish}>
					<label class="field">
						Pack name<input bind:value={name} maxlength="60" required />
					</label>
					<label class="field">
						Description (optional)
						<textarea bind:value={description} rows="3" maxlength="1000"></textarea>
					</label>
					<label class="field">
						Tags (optional, separated by commas)
						<input bind:value={tags} placeholder="ink, texture, comics" />
					</label>
					<LicencePicker bind:value={licence} />
					<Button type="submit" disabled={step === 'sending'}>
						{step === 'sending' ? 'Sharing…' : 'Share this pack'}
					</Button>
				</form>
			{:else if outcome?.status === 'published'}
				<p class="ok" role="status">Your pack is shared.</p>
				<p><a href="/brushes/{outcome.packId}">See your pack →</a></p>
			{:else}
				<p class="ok" role="status">
					Thanks! A person will look at your pack before it’s shared. New accounts’ first packs, and
					any picture our safety check wasn’t sure about, are looked at first.
				</p>
				<p><a href="/brushes">Back to the brushes</a></p>
			{/if}
		</Tile>

		<Tile span={2} tone="lilac">
			<h2>Your space</h2>
			<ul class="usage" aria-label="Your brush space">
				<li><b>{data.usage.packs.used}</b> of {data.usage.packs.limit} packs</li>
				<li>
					<b>{(data.usage.bytes.used / 1e6).toFixed(1)} MB</b> of
					{Math.round(data.usage.bytes.limit / 1e6)} MB
				</li>
				<li><b>{data.usage.today.used}</b> of {data.usage.today.limit} new packs today</li>
				<li>up to <b>{data.usage.brushesPerPack}</b> brushes a pack</li>
			</ul>
			<p>
				{#if data.donate}
					Your packs show a Donate button to your PayPal.
				{:else}
					Want a Donate button on your packs? Add your PayPal link on your
					<a href="/account">account page</a>.
				{/if}
			</p>
			<p class="muted">You keep every right to your brushes, and can remove them any time.</p>
		</Tile>
	</div>
</div>

<style>
	form {
		display: flex;
		flex-direction: column;
		gap: 14px;
	}
	.field {
		display: flex;
		flex-direction: column;
		gap: 6px;
		font-weight: 600;
		font-size: 14px;
	}
	.field input:not([type='file']),
	textarea {
		padding: 12px 14px;
		border: 2px solid var(--pp-track);
		border-radius: 14px;
		font: 500 16px var(--pp-font-body);
		background: var(--pp-ground);
	}
	.muted {
		color: var(--pp-muted);
		font-size: 14px;
		margin: 0;
	}
	.error {
		margin: 0 0 12px;
		padding: 12px 14px;
		border-radius: 12px;
		background: #fde4df;
		color: var(--pp-accent-ink);
		font-weight: 600;
	}
	.ok {
		font-weight: 600;
	}
	.found,
	.usage {
		margin: 0;
		padding-left: 20px;
		display: flex;
		flex-direction: column;
		gap: 4px;
	}
</style>
