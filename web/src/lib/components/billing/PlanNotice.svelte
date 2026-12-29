<script lang="ts">
	import { PLANS_HREF } from '#lib/plan-required.ts';

	/** A plan limit explained where it happened, with the way to the plans. */
	let { message }: { message: string } = $props();
</script>

<span role="status" class="text-text" data-testid="plan-notice">
	{message}
	<a href={PLANS_HREF} class="font-medium whitespace-nowrap text-info hover:underline">See plans</a>
</span>
