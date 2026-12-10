<script lang="ts">
	// Krayumi's mark: Yumi in profile on the orange circle, in its ink brush ring (the
	// small crop, made to read at header and tab sizes). Source art:
	// apps/native/packaging/icons/krayumi*.svg
	import mark from './krayumi-logo.svg';

	let { size = 34 }: { size?: number } = $props();
</script>

<img src={mark} width={size} height={size} alt="" aria-hidden="true" style="display: block" />
