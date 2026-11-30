/**
 * A pop-up that floats over the app beside what opened it (its parent element): above it
 * when there's room (over the canvas, never cut off by the timeline's height), else below,
 * always inside the window, scrolling when taller than the room there is. Lined up with
 * the parent's left edge, its right edge (class `right`) or its middle (`data-align="center"`). It closes on a
 * press anywhere outside it or Escape (`onclose`); a button marked `data-pop-toggle` in
 * the same parent opens and closes it itself, so a press there is left to it. `keep`: a
 * selector for a part of the page whose presses keep it open too (the frames a pop-up
 * works on, say).
 */
type Opts = (() => void) | { close: () => void; keep?: string };
export function popover(node: HTMLElement, opts: Opts) {
	let close = typeof opts === 'function' ? opts : opts.close;
	let keep = typeof opts === 'function' ? undefined : opts.keep;
	const anchor = node.parentElement ?? node;
	const MARGIN = 8;

	function place() {
		const a = anchor.getBoundingClientRect();
		const vw = window.innerWidth;
		const vh = window.innerHeight;
		node.style.position = 'fixed';
		node.style.right = 'auto';
		node.style.maxHeight = 'none';
		const w = node.offsetWidth;
		const h = node.scrollHeight;
		const left =
			node.dataset.align === 'center'
				? a.left + a.width / 2 - w / 2
				: node.classList.contains('right')
					? a.right - w
					: a.left;
		node.style.left = `${Math.max(MARGIN, Math.min(left, vw - w - MARGIN))}px`;
		const above = a.top - 2 * MARGIN;
		const below = vh - a.bottom - 2 * MARGIN;
		if (h <= above || above >= below) {
			node.style.top = 'auto';
			node.style.bottom = `${vh - a.top + MARGIN}px`;
			node.style.maxHeight = `${Math.max(120, above)}px`;
		} else {
			node.style.bottom = 'auto';
			node.style.top = `${a.bottom + MARGIN}px`;
			node.style.maxHeight = `${Math.max(120, below)}px`;
		}
		node.style.overflowY = 'auto';
	}

	function down(e: PointerEvent) {
		const t = e.target as Element | null;
		if (!t || node.contains(t)) return;
		const toggle = t.closest('[data-pop-toggle]');
		if (toggle && anchor.contains(toggle)) return;
		if (keep && t.closest(keep)) return;
		close();
	}
	function key(e: KeyboardEvent) {
		if (e.key !== 'Escape') return;
		e.stopPropagation();
		e.preventDefault();
		close();
	}

	place();
	const ro = new ResizeObserver(place);
	ro.observe(node);
	ro.observe(anchor);
	window.addEventListener('resize', place);
	window.addEventListener('scroll', place, true);
	window.addEventListener('pointerdown', down, true);
	window.addEventListener('keydown', key, true);
	return {
		update(o: Opts) {
			close = typeof o === 'function' ? o : o.close;
			keep = typeof o === 'function' ? undefined : o.keep;
		},
		destroy() {
			ro.disconnect();
			window.removeEventListener('resize', place);
			window.removeEventListener('scroll', place, true);
			window.removeEventListener('pointerdown', down, true);
			window.removeEventListener('keydown', key, true);
		}
	};
}
