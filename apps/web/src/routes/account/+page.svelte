<script lang="ts">
	import { enhance } from '$app/forms';
	import { invalidateAll } from '$app/navigation';
	import { onMount } from 'svelte';
	import Tile from '@krayumi/ui/Tile.svelte';
	import Button from '@krayumi/ui/Button.svelte';
	import { syncNow } from '#lib/sync.js';
	import { startRegistration } from '@simplewebauthn/browser';
	import type { PageProps } from './$types';

	let { data, form }: PageProps = $props();
	let syncState = $state<'idle' | 'syncing' | 'done' | 'error'>('idle');
	let confirmDelete = $state('');

	async function sync() {
		syncState = 'syncing';
		const ok = await syncNow();
		syncState = ok ? 'done' : 'error';
		if (ok) await invalidateAll(); // refresh the saved counts
	}
	onMount(sync);
	const since = $derived(new Date(data.account.created).toLocaleDateString());
	const day = (ms: number) => new Date(ms).toLocaleDateString();

	// adding a passkey (#766): a code from the app, then the browser makes one
	let passkeyCode = $state('');
	let passkeyName = $state('');
	let passkeyBusy = $state(false);
	let passkeyMessage = $state('');
	let passkeyAdded = $state(false);
	async function post(body: object) {
		const res = await fetch('/account/passkeys', {
			method: 'POST',
			headers: { 'content-type': 'application/json' },
			body: JSON.stringify(body)
		});
		const out = await res.json().catch(() => ({}));
		if (!res.ok) throw new Error(out.message ?? 'The passkey couldn’t be added.');
		return out;
	}
	async function addPasskey(e: SubmitEvent) {
		e.preventDefault();
		passkeyBusy = true;
		passkeyMessage = '';
		passkeyAdded = false;
		try {
			const { options } = await post({ step: 'options', code: passkeyCode });
			const response = await startRegistration({ optionsJSON: options });
			await post({ step: 'finish', response, name: passkeyName });
			passkeyAdded = true;
			passkeyCode = '';
			passkeyName = '';
			await invalidateAll();
		} catch (err) {
			const x = err as Error;
			passkeyMessage =
				x.name === 'NotAllowedError'
					? 'No passkey was made. Try again with a new code.'
					: x.name === 'InvalidStateError'
						? 'That device has a passkey for your account already.'
						: x.message;
		} finally {
			passkeyBusy = false;
		}
	}
</script>

<svelte:head><title>Account · Krayumi</title></svelte:head>

<div class="pp-page">
	<span class="pp-eyebrow">Account</span>
	<h1>{data.account.name || 'Your account'}</h1>
	{#if data.welcome}
		<p class="welcome" role="status">
			Welcome! Your guest drawings from this browser are now saved to your account.
		</p>
	{/if}

	<div class="pp-bento grid">
		<Tile tone="ink">
			<span class="pp-eyebrow on-ink">Saved drawings</span>
			<span class="big">{data.counts.attempts}</span>
			<span class="note">{data.counts.drills} drill sessions · member since {since}</span>
		</Tile>
		<Tile tone="yellow">
			<span class="pp-eyebrow ink">Sync</span>
			<span class="mid">
				{syncState === 'syncing'
					? 'Syncing…'
					: syncState === 'done'
						? 'Up to date'
						: syncState === 'error'
							? 'Couldn’t sync'
							: 'Ready'}
			</span>
			<div>
				<Button variant="dark" onclick={sync} disabled={syncState === 'syncing'}>Sync now</Button>
			</div>
		</Tile>
		<Tile span={2}>
			<h2>Profile</h2>
			<p class="muted">
				{data.account.email ?? 'No email'} · signs in with
				{[data.account.hasPassword && 'password', data.account.hasGoogle && 'Google']
					.filter(Boolean)
					.join(' and ')}
			</p>
			<form method="POST" action="?/rename" use:enhance class="row">
				<label class="grow">
					Display name<input name="name" value={data.account.name} maxlength="60" />
				</label>
				<Button type="submit" variant="outline">Save</Button>
			</form>
			{#if form?.saved === 'name'}<p class="ok" role="status">Saved.</p>{/if}
			{#if form?.failed === 'name'}<p class="error" role="alert">{form.message}</p>{/if}

			<h3>Change email</h3>
			{#if data.pendingEmail}
				<p class="pending" role="status">
					Waiting for you to open the link we sent to <b>{data.pendingEmail}</b>. Your email changes
					only then.
				</p>
				<form method="POST" action="?/cancelEmail" use:enhance>
					<Button type="submit" variant="outline">Cancel the change</Button>
				</form>
			{/if}
			<p class="muted">
				We send a link to the new email; it changes when you open it. Your old email is told.
			</p>
			<form method="POST" action="?/changeEmail" use:enhance>
				<label>
					New email<input
						name="email"
						type="email"
						autocomplete="email"
						maxlength="254"
						value={form?.failed === 'email' ? form.email : ''}
						required
					/>
				</label>
				{#if data.account.hasPassword}
					<label>
						Current password<input
							name="current"
							type="password"
							autocomplete="current-password"
							required
						/>
					</label>
				{/if}
				{#if data.account.twoFactor}
					<label>
						Code from your authenticator app<input
							name="code"
							inputmode="numeric"
							autocomplete="one-time-code"
							maxlength="11"
						/>
					</label>
				{/if}
				<div><Button type="submit" variant="outline">Change email</Button></div>
			</form>
			{#if form?.saved === 'email'}<p class="ok" role="status">
					Sent. Open the link in the new email’s inbox to finish.
				</p>{/if}
			{#if form?.saved === 'email-cancel'}<p class="ok" role="status">Cancelled.</p>{/if}
			{#if form?.failed === 'email'}<p class="error" role="alert">{form.message}</p>{/if}
		</Tile>

		{#if !data.account.emailVerified}
			<Tile span={2} tone="yellow">
				<h2>Confirm your email</h2>
				<p>
					We sent a link to <b>{data.account.email}</b>. Open it to confirm the email is yours: you
					need that to share brushes, report a pack or add a Donate link.
				</p>
				<form method="POST" action="?/resendVerification" use:enhance>
					<Button type="submit" variant="outline">Send the link again</Button>
				</form>
				{#if form?.saved === 'verify'}<p class="ok" role="status">Sent. Check your inbox.</p>{/if}
				{#if form?.failed === 'verify'}<p class="error" role="alert">{form.message}</p>{/if}
			</Tile>
		{/if}

		<Tile span={2}>
			<h2>Two-step sign-in</h2>
			{#if form?.recoveryCodes}
				<p class="ok" role="status">Two-step sign-in is on.</p>
				<p>
					<b>Keep these recovery codes somewhere safe.</b> Each signs you in once if you lose your phone.
					They’re shown only now.
				</p>
				<ul class="codes" aria-label="Recovery codes">
					{#each form.recoveryCodes as c (c)}<li><code>{c}</code></li>{/each}
				</ul>
			{:else if data.twoFactor.on}
				<p>
					On: signing in asks for a code from your authenticator app. Recovery codes left:
					<b>{data.twoFactor.recoveryLeft}</b>.
				</p>
				<form method="POST" action="?/twoFactorOff" use:enhance class="row">
					<label>
						Code to turn it off<input
							name="code"
							inputmode="numeric"
							autocomplete="one-time-code"
							maxlength="11"
						/>
					</label>
					<Button type="submit" variant="outline">Turn off</Button>
				</form>
				{#if form?.failed === 'twofa-off'}<p class="error" role="alert">{form.message}</p>{/if}

				<h3>Passkeys</h3>
				<p class="muted">
					Sign in with your phone, computer or security key (fingerprint, face or PIN) instead of
					typing a code. Your authenticator app and recovery codes keep working.
				</p>
				{#if data.twoFactor.passkeys.length}
					<ul class="passkeys">
						{#each data.twoFactor.passkeys as k (k.id)}
							<li>
								<span>
									<b>{k.name}</b>
									<span class="muted">
										added {day(k.created)}{k.lastUsed ? ` · last used ${day(k.lastUsed)}` : ''}
									</span>
								</span>
								<form method="POST" action="?/passkeyRemove" use:enhance>
									<input type="hidden" name="id" value={k.id} />
									<Button type="submit" variant="outline">Remove</Button>
								</form>
							</li>
						{/each}
					</ul>
				{/if}
				<form onsubmit={addPasskey} class="row">
					<label>
						Code to add a passkey<input
							bind:value={passkeyCode}
							inputmode="numeric"
							autocomplete="one-time-code"
							maxlength="11"
							size="8"
							required
						/>
					</label>
					<label class="grow">
						Name (optional)<input bind:value={passkeyName} placeholder="My phone" maxlength="40" />
					</label>
					<Button type="submit" disabled={passkeyBusy}>
						{passkeyBusy ? 'Waiting…' : 'Add a passkey'}
					</Button>
				</form>
				{#if passkeyAdded}<p class="ok" role="status">Passkey added.</p>{/if}
				{#if passkeyMessage}<p class="error" role="alert">{passkeyMessage}</p>{/if}
				{#if form?.saved === 'passkey-removed'}<p class="ok" role="status">Passkey removed.</p>{/if}
			{:else if data.twoFactor.setup}
				<p>
					Scan this with an authenticator app (Google Authenticator, Microsoft Authenticator,
					1Password, Aegis…), then type the 6-digit code it shows.
				</p>
				<img
					class="qr"
					src={data.twoFactor.setup.qr}
					alt="QR code for your authenticator app"
					width="200"
					height="200"
				/>
				<p class="muted">Can’t scan? Type this key: <code>{data.twoFactor.setup.secret}</code></p>
				<form method="POST" action="?/twoFactorConfirm" use:enhance class="row">
					<label>
						Code from the app<input
							name="code"
							inputmode="numeric"
							autocomplete="one-time-code"
							maxlength="6"
							required
						/>
					</label>
					<Button type="submit">Turn on</Button>
				</form>
				{#if form?.failed === 'twofa'}<p class="error" role="alert">{form.message}</p>{/if}
			{:else}
				<p>
					A code from your phone as well as your password. Needed to share brushes; a good idea for
					everyone.
				</p>
				<form method="POST" action="?/twoFactorStart" use:enhance>
					<Button type="submit">Set up two-step sign-in</Button>
				</form>
			{/if}
			{#if form?.saved === 'twofa-off'}<p class="ok" role="status">Two-step sign-in is off.</p>{/if}
		</Tile>

		<Tile span={2}>
			<h2>Donate link</h2>
			<p class="muted">
				Your community brushes show a Donate button that opens this link. It goes straight to your
				PayPal: Krayumi never touches the money. Use your PayPal.me link or a PayPal Donate button
				link.
			</p>
			<form method="POST" action="?/donate" use:enhance class="row">
				{#if data.account.twoFactor}
					<label>
						Code from your app<input
							name="code"
							inputmode="numeric"
							autocomplete="one-time-code"
							maxlength="11"
							size="8"
						/>
					</label>
				{/if}
				<label class="grow">
					PayPal link<input
						name="donate"
						inputmode="url"
						placeholder="paypal.me/yourname"
						value={form?.failed === 'donate' ? form.donate : (data.account.donate ?? '')}
						maxlength="300"
					/>
				</label>
				<Button type="submit" variant="outline">Save</Button>
			</form>
			{#if form?.saved === 'donate'}<p class="ok" role="status">Saved.</p>{/if}
			{#if form?.failed === 'donate'}<p class="error" role="alert">{form.message}</p>{/if}
		</Tile>

		<Tile span={2}>
			<h2>{data.account.hasPassword ? 'Change password' : 'Add a password'}</h2>
			<form method="POST" action="?/password" use:enhance>
				{#if data.account.hasPassword}
					<label>
						Current password<input
							name="current"
							type="password"
							autocomplete="current-password"
							required
						/>
					</label>
				{/if}
				{#if data.account.twoFactor}
					<label>
						Code from your authenticator app<input
							name="code"
							inputmode="numeric"
							autocomplete="one-time-code"
							maxlength="11"
						/>
					</label>
				{/if}
				<label>
					New password<input
						name="new"
						type="password"
						autocomplete="new-password"
						minlength="8"
						required
					/>
				</label>
				<div><Button type="submit" variant="outline">Update password</Button></div>
			</form>
			{#if form?.form === 'password' && form?.message}<p class="error" role="alert">
					{form.message}
				</p>{/if}
			{#if form?.saved === 'password'}<p class="ok" role="status">
					Password updated. Other devices were signed out.
				</p>{/if}
		</Tile>

		<Tile span={2}>
			<h2>Community brushes</h2>
			<p class="muted">What your published brushes use of your space.</p>
			<ul class="usage" aria-label="Community brush usage">
				<li>
					<b>{data.brushes.packs.used}</b> of {data.brushes.packs.limit} packs
				</li>
				<li>
					<b>{(data.brushes.bytes.used / 1e6).toFixed(1)} MB</b> of
					{Math.round(data.brushes.bytes.limit / 1e6)} MB
				</li>
				<li>
					<b>{data.brushes.today.used}</b> of {data.brushes.today.limit} new packs today
				</li>
				<li>up to <b>{data.brushes.brushesPerPack}</b> brushes a pack</li>
			</ul>
			<p class="muted"><a href="/community/rules">Community brush rules</a></p>
		</Tile>

		{#if data.apps.length}
			<Tile span={2}>
				<h2>Linked apps</h2>
				<p class="muted">Krayumi apps that bring your brushes and favourites with them.</p>
				<ul class="apps" aria-label="Linked apps">
					{#each data.apps as a (a.id)}
						<li>
							<span>
								<b>{a.name}</b> · linked {new Date(
									a.created_at
								).toLocaleDateString()}{a.last_used_at
									? ` · last used ${new Date(a.last_used_at).toLocaleDateString()}`
									: ''}
							</span>
							<form method="POST" action="?/unlink" use:enhance>
								<input type="hidden" name="id" value={a.id} />
								<Button type="submit" variant="outline">Unlink</Button>
							</form>
						</li>
					{/each}
				</ul>
			</Tile>
		{/if}

		<Tile span={2}>
			<h2>Your data</h2>
			<p class="muted">Everything we store about you: your email, name and practice history.</p>
			<div class="row">
				<Button href="/account/export" variant="outline">Download my data</Button>
				<form method="POST" action="/logout">
					<Button type="submit" variant="dark">Sign out</Button>
				</form>
			</div>
		</Tile>

		<Tile span={2}>
			<h2>Delete account</h2>
			<p class="muted">
				This permanently deletes your account and all saved progress. It can’t be undone.
			</p>
			<form method="POST" action="?/delete" use:enhance class="row">
				<label class="grow">
					Type DELETE to confirm<input
						name="confirm"
						bind:value={confirmDelete}
						autocomplete="off"
					/>
				</label>
				<Button type="submit" disabled={confirmDelete !== 'DELETE'}>Delete forever</Button>
			</form>
			{#if form?.form === 'delete' && form?.message}<p class="error" role="alert">
					{form.message}
				</p>{/if}
		</Tile>
	</div>
</div>

<style>
	.codes {
		display: grid;
		grid-template-columns: repeat(2, max-content);
		gap: 6px 24px;
		padding-left: 20px;
	}
	.qr {
		width: 200px;
		height: 200px;
		background: #fff;
		border-radius: 12px;
	}
	h3 {
		font-size: 17px;
		font-weight: 700;
		margin: 18px 0 0;
	}
	.pending {
		margin: 0;
		padding: 10px 14px;
		border-radius: 12px;
		background: var(--pp-lilac);
	}
	.passkeys,
	.apps {
		list-style: none;
		padding: 0;
		margin: 0;
		display: flex;
		flex-direction: column;
		gap: 10px;
	}
	.passkeys li,
	.apps li {
		display: flex;
		justify-content: space-between;
		align-items: center;
		gap: 12px;
		flex-wrap: wrap;
	}
	.usage {
		list-style: none;
		padding: 0;
		margin: 0;
		display: flex;
		flex-wrap: wrap;
		gap: 8px 24px;
		font-size: 17px;
	}
	h1 {
		font-size: clamp(40px, 6vw, 64px);
		line-height: 0.95;
		margin: 4px 0 16px;
	}
	h2 {
		font-size: 22px;
		font-weight: 700;
	}
	.welcome {
		margin: 0 0 16px;
		padding: 14px 18px;
		border-radius: 16px;
		background: var(--pp-lilac);
		font-weight: 600;
	}
	.grid {
		grid-auto-rows: minmax(160px, auto);
	}
	.big {
		font-family: var(--pp-font-display);
		font-weight: 800;
		font-size: 72px;
		line-height: 0.85;
		margin-top: auto;
	}
	.mid {
		font-family: var(--pp-font-display);
		font-weight: 700;
		font-size: 26px;
		margin-top: auto;
	}
	.on-ink {
		color: var(--pp-on-ink-muted);
	}
	.ink {
		color: var(--pp-ink);
	}
	.note {
		font-size: 14px;
		opacity: 0.85;
	}
	.muted {
		margin: 0;
		color: var(--pp-muted);
	}
	form {
		display: flex;
		flex-direction: column;
		gap: 12px;
	}
	.row {
		flex-direction: row;
		flex-wrap: wrap;
		align-items: flex-end;
		gap: 12px;
		display: flex;
	}
	.grow {
		flex: 1 1 200px;
	}
	label {
		display: flex;
		flex-direction: column;
		gap: 6px;
		font-weight: 600;
		font-size: 14px;
	}
	input {
		padding: 12px 14px;
		border: 2px solid var(--pp-track);
		border-radius: 12px;
		font: 500 15px var(--pp-font-body);
		background: var(--pp-ground);
	}
	.error {
		margin: 0;
		color: var(--pp-accent-ink);
		font-weight: 600;
	}
	.ok {
		margin: 0;
		color: var(--pp-cat-env);
		font-weight: 600;
	}
</style>
