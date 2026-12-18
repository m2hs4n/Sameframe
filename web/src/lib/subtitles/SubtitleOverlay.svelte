<script lang="ts">
	/**
	 * Sameframe's own subtitle renderer (DESIGN §9.2): bottom-centred inside the player box (so it
	 * is in real fullscreen and in the fill-window fallback too), lifted above the control bar
	 * while that is visible, one `dir="auto"` line per cue line so Persian, Arabic and Hebrew read
	 * right-to-left, sized from the player's height. Driven by the video clock
	 * (`requestVideoFrameCallback`, else `timeupdate` + rAF while playing).
	 *
	 * Above the paused centre button (clicks pass through), below the bar, chips and error
	 * overlays (z-10). Hidden from screen readers: they would read every line as it appears.
	 */
	import type { Cue, CueIndex, CueLine } from './cues';
	import type { SubStyle } from './prefs';

	type Props = {
		video: HTMLVideoElement | null;
		index: CueIndex | null;
		offset: number;
		style: SubStyle;
		/** Distance from the bottom edge (px) while the control bar is up; null when it is hidden. */
		lift: number | null;
	};
	let { video, index, offset, style, lift }: Props = $props();

	let active = $state.raw<Cue[]>([]);
	/** What is shown, outside the reactive graph (the clock loop must not depend on it). */
	let shown: Cue[] = [];
	function show(next: Cue[]) {
		if (same(next, shown)) return;
		shown = next;
		active = next;
	}

	function same(a: Cue[], b: Cue[]) {
		return a.length === b.length && a.every((c, i) => c === b[i]);
	}

	$effect(() => {
		const v = video;
		const idx = index;
		const off = offset;
		if (!v || !idx || !idx.size) {
			show([]);
			return;
		}
		const update = (t = v.currentTime) => show(idx.at(t - off));
		update();

		let vfc = 0;
		let raf = 0;
		// Not in every browser yet (older Firefox / Safari), whatever the DOM types say.
		const frameApi: { requestVideoFrameCallback?: unknown } = v;
		const hasVfc = typeof frameApi.requestVideoFrameCallback === 'function';
		const onFrame = (_now: number, meta: { mediaTime: number }) => {
			update(meta.mediaTime);
			vfc = v.requestVideoFrameCallback(onFrame);
		};
		const tick = () => {
			update();
			raf = v.paused ? 0 : requestAnimationFrame(tick);
		};
		const kick = () => {
			update();
			if (!hasVfc && !raf && !v.paused) raf = requestAnimationFrame(tick);
		};
		if (hasVfc) vfc = v.requestVideoFrameCallback(onFrame);
		else kick();
		// Paused seeks, rate changes and new sources present no frames on every browser.
		const events = ['timeupdate', 'seeked', 'seeking', 'play', 'pause', 'ratechange', 'loadeddata'];
		for (const e of events) v.addEventListener(e, kick);
		return () => {
			for (const e of events) v.removeEventListener(e, kick);
			if (vfc) v.cancelVideoFrameCallback(vfc);
			if (raf) cancelAnimationFrame(raf);
		};
	});

	/** Builds a line's DOM from its runs: text nodes and `<i> <b> <u>` only, never HTML. */
	function renderLine(node: HTMLElement, line: CueLine) {
		const draw = (l: CueLine) => {
			node.replaceChildren(
				...l.map((run) => {
					let el: Node = document.createTextNode(run.text);
					for (const tag of ['u', 'b', 'i'] as const) {
						if (!run[tag]) continue;
						const wrap = document.createElement(tag);
						wrap.appendChild(el);
						el = wrap;
					}
					return el;
				})
			);
		};
		draw(line);
		return { update: draw };
	}
</script>

<div
	class="sub-layer [container-type:size] pointer-events-none absolute inset-0 z-[5]"
	aria-hidden="true"
	data-testid="subtitles"
	data-size={style.size}
	data-bg={style.background}
>
	{#if active.length}
		<div
			class="sub-block absolute inset-x-0 flex flex-col items-center motion-safe:transition-[bottom] motion-safe:duration-150"
			style:bottom={lift != null ? `${lift}px` : undefined}
		>
			{#each active as cue (cue)}
				{#each cue.lines as line, i (i)}
					<div class="sub-line" dir="auto" data-testid="subtitle-line">
						<span class="sub-text" use:renderLine={line}></span>
					</div>
				{/each}
			{/each}
		</div>
	{/if}
</div>

<style>
	.sub-block {
		bottom: max(12px, 6cqh);
		/* Persian / Arabic need fonts that shape them well; no web fonts (CSP, DESIGN §2). */
		font-family:
			system-ui,
			-apple-system,
			'Segoe UI',
			Tahoma,
			'Noto Sans',
			'Noto Sans Arabic',
			'Vazirmatn',
			'Geeza Pro',
			'DejaVu Sans',
			Arial,
			sans-serif;
		font-weight: 500;
		line-height: 1.3;
		color: #fff;
		gap: 0.08em;
	}
	.sub-layer[data-size='S'] .sub-block {
		font-size: max(12px, 3.8cqh);
	}
	.sub-layer[data-size='M'] .sub-block {
		font-size: max(14px, 4.8cqh);
	}
	.sub-layer[data-size='L'] .sub-block {
		font-size: max(16px, 6cqh);
	}
	.sub-layer[data-size='XL'] .sub-block {
		font-size: max(19px, 7.4cqh);
	}
	.sub-line {
		max-width: 80%;
		text-align: center;
		unicode-bidi: plaintext;
		white-space: pre-wrap;
		overflow-wrap: anywhere;
	}
	.sub-text {
		padding: 0.04em 0.3em;
		border-radius: 0.15em;
		-webkit-box-decoration-break: clone;
		box-decoration-break: clone;
		/* An outline plus a soft halo: legible over bright frames without a box. */
		text-shadow:
			0.05em 0 0.04em #000,
			-0.05em 0 0.04em #000,
			0 0.05em 0.04em #000,
			0 -0.05em 0.04em #000,
			0 0.06em 0.16em #000,
			0 0 0.4em rgb(0 0 0 / 0.55);
	}
	.sub-layer[data-bg='dim'] .sub-text {
		background: rgb(0 0 0 / 0.55);
	}
	.sub-layer[data-bg='solid'] .sub-text {
		background: rgb(0 0 0 / 0.9);
		text-shadow: none;
	}
</style>
