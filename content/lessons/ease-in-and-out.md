---
title: Slow in and slow out
skill: animation
minutes: 4
summary: Things start slowly, speed up, and slow down before they stop. Easing is the spacing that makes a move feel alive instead of mechanical.
learn:
  - Easing out of a pose and into the next
  - When not to ease: impacts and snaps
  - Easing with drawings and with motion keys
drill: ghosted-lines
next: arcs
---

## Nothing starts at full speed

Pick up a cup and watch your hand. It starts gently, speeds up, then slows as it reaches your mouth. That is **slow out** (easing out of the first pose) and **slow in** (easing into the last). In spacing terms: drawings bunched near each key, spread in the middle.

Without easing, a move looks like it was switched on and off. With easing, the same move has intention and weight.

<svg viewBox="0 0 320 180" role="img" aria-label="A swinging arm drawn at seven positions along an arc; the positions are crowded at both ends of the swing and far apart in the middle." fill="none" stroke="currentColor" stroke-width="2.5" stroke-linecap="round" stroke-linejoin="round">
<path d="M160 20 L80 130 M160 20 L100 145 M160 20 L130 156 M160 20 L160 160 M160 20 L190 156 M160 20 L220 145 M160 20 L240 130" class="faint" />
<path d="M80 130 Q160 190 240 130" class="accent" stroke-dasharray="4 4" />
<g class="label" stroke="none" fill="currentColor" font-size="12"><text x="40" y="170">ease out</text><text x="230" y="170">ease in</text><text x="140" y="178">fast</text></g>
</svg>

## How much to ease

A big, heavy move eases a lot: many drawings near the ends. A quick, light one eases a little. A common pattern for a 12-frame move on twos: of the 5 in-betweens, put 2 close to the first key, 1 in the middle, 2 close to the last. Use the onion skin to see the bunching.

## When not to ease

Impacts do not ease in: a fist hitting a table, a ball hitting the ground. The object is fastest at the moment of contact, so the last drawings before it are *widest* apart. Snaps and takes are the same: no slow in, the pose just arrives, often with a small overshoot.

## Easing with motion keys

When you move a whole layer with motion keys, Krayumi lets you set each key's ease (in, out, both) or draw the timing curve yourself. A flat start and end on the curve is slow in and slow out; a steep end is an impact. Drawn animation and motion keys follow the same rule: look at the spacing, not only at the poses.
