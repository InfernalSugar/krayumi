<script lang="ts" module>
	/** How a report went (the app's `bug_report_send`). */
	export type BugOutcome =
		| { kind: 'filed'; number: number; url: string }
		| { kind: 'kept' }
		| { kind: 'refused'; why: string };

	/** The longest title and text the website takes (its MAX_TITLE, MAX_TEXT). */
	export const MAX_TITLE = 120;
	export const MAX_TEXT = 6000;

	/** What's wrong with a report before it can go, or null when it's ready. */
	export function notReady(title: string, what: string, steps: string): string | null {
		const [t, w] = [title.trim(), what.trim()];
		if (t.length < 3) return 'Give it a short title.';
		if (w.length < 3) return 'Say what happened.';
		if (t.length > MAX_TITLE) return 'The title is too long.';
		if (w.length > MAX_TEXT || steps.length > MAX_TEXT)
			return 'That’s too long to send: shorten it a little.';
		return null;
	}
</script>

<script lang="ts">
	/**
	 * Report a bug: a title, what happened, how to make it happen again, and (on unless
	 * switched off) the app's details. The app's Rust side sends it to the website, which
	 * files it as a public GitHub issue; offline, it's kept and sent again later.
	 */
	let {
		details,
		onclose
	}: {
		/** the app's details as they'd be sent (version, system, window, workspace, tool) */
		details: Record<string, string>;
		onclose: () => void;
	} = $props();

	let el = $state<HTMLDialogElement>();
	let first = $state<HTMLInputElement>();
	let title = $state('');
	let what = $state('');
	let steps = $state('');
	let withDetails = $state(true);
	let sending = $state(false);
	let tried = $state(false);
	let outcome = $state<BugOutcome | null>(null);
	let failed = $state('');

	const problem = $derived(notReady(title, what, steps));
	const STEPS_HINT = '1. Draw a line\n2. Press Ctrl+Z twice';

	$effect(() => {
		if (el && !el.open) {
			el.showModal();
			first?.focus();
		}
	});

	async function send() {
		tried = true;
		if (problem || sending) return;
		sending = true;
		failed = '';
		try {
			const { invoke } = await import('@tauri-apps/api/core');
			outcome = await invoke<BugOutcome>('bug_report_send', {
				report: {
					title: title.trim(),
					what: what.trim(),
					steps: steps.trim(),
					app: withDetails ? details : {}
				}
			});
		} catch (e) {
			failed = typeof e === 'string' ? e : 'It couldn’t be sent. Try again in a moment.';
		} finally {
			sending = false;
		}
	}
</script>

<dialog
	bind:this={el}
	class="bug"
	aria-labelledby="bug-title"
	oncancel={(e) => {
		e.preventDefault();
		if (!sending) onclose();
	}}
>
	<h2 id="bug-title">Report a bug</h2>
	{#if outcome && outcome.kind !== 'refused'}
		<p class="done" role="status">
			{#if outcome.kind === 'filed'}
				Thank you! It’s filed{outcome.number ? ` as #${outcome.number}` : ''}.
				{#if outcome.url}
					<!-- (an outside page: no resolve()) -->
					<!-- eslint-disable-next-line svelte/no-navigation-without-resolve -->
					<a href={outcome.url} target="_blank" rel="noreferrer">See it on GitHub</a>
				{/if}
			{:else}
				You’re offline (or the website is busy), so it’s kept on this computer and sent the next
				time Krayumi starts.
			{/if}
		</p>
		<div class="actions">
			<button type="button" class="go" onclick={onclose}>Done</button>
		</div>
	{:else}
		<p class="note">
			It becomes a public issue on Krayumi’s GitHub page, so don’t include anything private.
		</p>
		<label>
			<span>Title</span>
			<input
				bind:this={first}
				bind:value={title}
				maxlength={MAX_TITLE}
				placeholder="Undo skips a stroke"
			/>
		</label>
		<label>
			<span>What happened?</span>
			<textarea bind:value={what} rows="4" maxlength={MAX_TEXT}></textarea>
		</label>
		<label>
			<span>How can we make it happen again? <i>(if you know)</i></span>
			<textarea bind:value={steps} rows="3" maxlength={MAX_TEXT} placeholder={STEPS_HINT}
			></textarea>
		</label>
		<label class="check">
			<input type="checkbox" bind:checked={withDetails} />
			<span>Include the app’s details</span>
		</label>
		{#if withDetails}
			<p class="details" title="Only this is sent with it: no project, file, name or email">
				{Object.values(details).join(' · ')}
			</p>
		{/if}
		{#if outcome?.kind === 'refused'}
			<p class="err" role="alert">{outcome.why}</p>
		{:else if failed}
			<p class="err" role="alert">{failed}</p>
		{:else if tried && problem}
			<p class="err" role="alert">{problem}</p>
		{/if}
		<div class="actions">
			<button type="button" onclick={onclose} disabled={sending}>Cancel</button>
			<button type="button" class="go" onclick={send} disabled={sending}>
				{sending ? 'Sending…' : 'Send'}
			</button>
		</div>
	{/if}
</dialog>

<style>
	.bug {
		width: min(480px, calc(100vw - 32px));
		padding: 20px;
		border: 0;
		border-radius: 20px;
		background: var(--pp-paper, #fffdf6);
		color: var(--pp-ink, #16161a);
		font: 14px var(--pp-font-body);
		box-shadow: 0 24px 60px rgba(0, 0, 0, 0.3);
	}
	.bug::backdrop {
		background: rgba(22, 22, 26, 0.4);
	}
	h2 {
		margin: 0 0 6px;
		font: 700 20px var(--pp-font-display);
	}
	p {
		margin: 0 0 12px;
	}
	.note,
	.details {
		color: var(--pp-muted);
		font-size: 13px;
	}
	.details {
		margin-top: -4px;
	}
	label {
		display: flex;
		flex-direction: column;
		gap: 4px;
		margin-bottom: 12px;
		font-weight: 600;
	}
	label i {
		font-weight: 400;
		color: var(--pp-muted);
	}
	label.check {
		flex-direction: row;
		align-items: center;
		gap: 8px;
		font-weight: 500;
	}
	input:not([type='checkbox']),
	textarea {
		padding: 8px 10px;
		border: 1px solid var(--pp-track);
		border-radius: 10px;
		background: var(--pp-surface);
		color: inherit;
		font: 400 14px var(--pp-font-body);
		resize: vertical;
	}
	input[type='checkbox'] {
		accent-color: var(--pp-accent);
	}
	.err {
		color: #c0392b;
		font-weight: 600;
	}
	.done a {
		color: var(--pp-accent-strong);
	}
	.actions {
		display: flex;
		justify-content: flex-end;
		gap: 8px;
		margin-top: 8px;
	}
	button {
		min-width: 80px;
		padding: 8px 14px;
		border: 0;
		border-radius: 10px;
		background: var(--pp-surface-sunk);
		color: inherit;
		font: inherit;
		cursor: pointer;
	}
	button.go {
		background: var(--pp-ink, #16161a);
		color: var(--pp-on-ink);
	}
	button:disabled {
		opacity: 0.6;
		cursor: default;
	}
</style>
