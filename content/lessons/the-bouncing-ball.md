---
title: The bouncing ball
skill: animation
minutes: 5
summary: The first exercise every animator does: a ball that falls, squashes on contact, stretches as it speeds up, and keeps its volume the whole way.
learn:
  - Keys for a bounce: top, contact, top
  - Squash and stretch without changing the volume
  - Losing height bounce after bounce
drill: ellipse-pages
next: ease-in-and-out
---

## Three keys

Start with the **keys**: the ball at the top of the arc, the ball touching the ground (**contact**), and the ball back at the top. Draw those three first, on separate drawings, and play them. It will look jerky, and that is fine: the keys tell the story, the in-betweens only smooth it.

## Spacing under gravity

Gravity makes the ball slow at the top and fast near the ground. So the in-betweens bunch up near the top key and spread out near the contact. Draw them in that order: the middle one first (the **breakdown**), then the ones between.

## Squash and stretch

As the ball speeds up it **stretches** along its path, a little longer and thinner. On contact it **squashes**: flatter and wider. Leaving the ground it stretches again, then becomes round as it slows at the top.

The golden rule: the ball keeps the **same volume**. If it gets wider it must get shorter. Change both, or it will look like it is inflating.

<svg viewBox="0 0 320 180" role="img" aria-label="A ball bouncing along the ground in an arc: round at the top, stretched tall as it falls fast, squashed flat where it touches the ground, then stretched again as it rises." fill="none" stroke="currentColor" stroke-width="2.5" stroke-linecap="round" stroke-linejoin="round">
<path d="M10 160 H310" class="faint" />
<path d="M30 30 Q80 30 110 150 Q140 40 190 40 Q240 40 262 150" class="faint" stroke-dasharray="4 5" />
<circle cx="30" cy="30" r="12" />
<ellipse cx="96" cy="110" rx="9" ry="16" />
<ellipse cx="110" cy="152" rx="18" ry="8" class="accent" />
<ellipse cx="126" cy="108" rx="9" ry="15" />
<circle cx="190" cy="40" r="12" />
<ellipse cx="262" cy="152" rx="17" ry="8" class="accent" />
<g class="label" stroke="none" fill="currentColor" font-size="12"><text x="14" y="16">top (key)</text><text x="84" y="176">contact (key)</text><text x="132" y="96">stretch</text></g>
</svg>

## Losing energy

A real ball loses energy each bounce: each arc is lower and shorter, and the timing gets quicker. Plan the arcs as a series of hills getting smaller, then animate each one. A rubber ball squashes a lot; a bowling ball barely squashes and bounces low. Try both: the same keys with different squash and spacing teach you how material feels in motion.
