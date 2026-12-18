---
title: Colour in shadows and reflected light
skill: colour
minutes: 5
summary: Shadows are never just darker versions of the object: they take colour from the sky, nearby surfaces and the object itself.
learn:
  - What colours a shadow
  - Bounce light picking up nearby colours
  - Keeping shadows transparent, not muddy
drill: form-shading-spheres
next: local-colour-and-light
---

## Three sources

A shadow's colour comes from: what **fills** it (the sky, a lamp, a window), what it **bounces** off (the floor, a wall), and the **object's own colour** seen in dim light. Ask which of these is strongest in your scene.

<svg viewBox="0 0 320 180" role="img" aria-label="A white sphere on a red floor: the bottom of the sphere's shadow side has a pinkish band labelled bounce from the red floor." fill="none" stroke="currentColor" stroke-width="2.5" stroke-linecap="round" stroke-linejoin="round">
<path d="M20 160 H300" class="faint" /><rect x="20" y="160" width="280" height="14" fill="currentColor" fill-opacity="0.35" stroke="none" />
<circle cx="150" cy="100" r="56" /><path d="M110 140 Q150 160 190 140" class="accent" stroke-width="6" />
<g class="label" stroke="none" fill="currentColor" font-size="12"><text x="196" y="150">bounce from the red floor</text></g>
</svg>

## Bounce light

A white cup on a red table has a pinkish glow low on its shadow side: red light bouncing up from the table. That is **reflected light** with colour. Keep it darker than the lit side, but let it carry the colour of what is near.

## Transparent shadows

Shadows look best slightly **less saturated** than the light but not grey and not black. Paint the shadow as one flat, clean colour first, then add the bounce inside it. Working on a Multiply layer keeps shadows transparent over the colours below.
