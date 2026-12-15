<script lang="ts">
	import { Skeleton } from '#lib/ui';
</script>

<div class="overflow-hidden rounded-card border border-line bg-surface" aria-hidden="true">
	<Skeleton class="aspect-video w-full" rounded="sm" />
	<div class="flex flex-col gap-2 p-3">
		<Skeleton class="h-5 w-2/3" />
		<Skeleton class="h-4 w-1/2" />
		<div class="mt-1 flex items-center gap-2">
			<Skeleton class="size-5" rounded="full" />
			<Skeleton class="h-4 w-24" />
		</div>
	</div>
</div>
