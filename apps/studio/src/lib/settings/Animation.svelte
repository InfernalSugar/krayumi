<script lang="ts">
	/** Preferences: the timeline. */
	import { settings, tidySettings } from '../settings.svelte';
	import './prefs.css';
</script>

<div class="pp-prefs" onchange={tidySettings}>
	<label class="row">
		<input type="checkbox" bind:checked={settings.newFollowsHold} />
		<span>
			A new drawing (N) is held as long as the one before it
			<small>(off: it starts one frame long; on twos, on: it's on twos too)</small>
		</span>
	</label>
	<p class="row">
		<span>
			<small>
				Keys: F6 inserts a keyframe, F7 a blank keyframe, F5 holds a frame longer, Shift+F5 takes a
				frame away, Shift+F6 takes the keyframe away. Change them under Shortcuts.
			</small>
		</span>
	</p>
</div>
