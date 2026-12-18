---
title: Overlapping action and drag
skill: animation
minutes: 5
summary: Different parts of a body move at different times: the hips lead, the head follows, hair and cloth drag behind. Offsetting them makes motion fluid.
learn:
  - Leading and following parts
  - Drag on loose parts: hair, tails, clothes
  - Offsetting timing by a few frames
drill: gesture-30-second
next: keys-breakdowns-inbetweens
---

## Not everything moves at once

When a character turns, the eyes lead, then the head, then the shoulders, then the hips. When they stop, the parts stop in a similar order. This **overlapping action** is why animation by experts looks fluid: no two parts hit their poses on the same frame.

## Drag

Loose things (hair, tails, ears, scarves, a belly) are pulled along by the body and arrive late. This **drag** means a ponytail points backwards while the head turns forwards, then swings through and overshoots. Draw the loose part as following the body's path a few frames behind.

<svg viewBox="0 0 320 180" role="img" aria-label="A character turning to the right: the body is already turned, the head is halfway, and the long ponytail still trails to the left, drawn with a curved wavy line." fill="none" stroke="currentColor" stroke-width="2.5" stroke-linecap="round" stroke-linejoin="round">
<circle cx="150" cy="60" r="22" /><path d="M150 82 L150 150 M150 100 L190 120 M150 100 L118 122 M150 150 L136 176 M150 150 L166 176" />
<path d="M134 50 Q96 56 70 40 Q50 30 30 44" class="accent" />
<path d="M190 60 H230 M222 52 L232 60 L222 68" class="faint" />
<g class="label" stroke="none" fill="currentColor" font-size="12"><text x="20" y="30">hair drags behind</text><text x="200" y="44">turns this way</text></g>
</svg>

## Offset by frames

A simple method: animate the main body first, completely. Then animate the head 2 frames later than the torso, the hair 2 to 4 frames after the head, and the tip of the hair later still. On the timeline you can literally slide a layer's cels a couple of frames to the right to test an offset.

## Successive breaking of joints

A whip, a tail or an arm swinging moves joint by joint: the shoulder starts, the elbow follows, the wrist last, and the fingers flick at the very end. Each joint bends then straightens in turn. Getting this order right is what makes a wave or a throw feel like it has a real spine.
