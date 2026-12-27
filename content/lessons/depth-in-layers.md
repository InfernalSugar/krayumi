---
title: Foreground, middle ground, background
skill: environment
minutes: 5
summary: Building a scene as three planes of depth, each with its own value range and detail, so the picture reads as space instead of a flat pattern.
learn:
  - The three planes of a scene
  - Giving each plane its own values
  - Overlap and size to push depth
drill: atmospheric-layers
next: eye-level-and-scale
---

## Three planes

Most environments read clearly when you design them as three planes: the **foreground** (close, big, dark or high contrast), the **middle ground** (where the action usually is) and the **background** (far, small, pale and soft). Thumbnail them as three flat shapes first.

<svg viewBox="0 0 320 180" role="img" aria-label="A landscape split into three bands: a dark tree in the foreground, mid-grey hills in the middle, and pale mountains in the background." fill="none" stroke="currentColor" stroke-width="2.5" stroke-linecap="round" stroke-linejoin="round">
<path d="M10 70 L80 40 L140 70 L200 30 L310 70" class="faint" /><path d="M10 120 Q120 90 200 116 T310 110" /><path d="M10 170 H310" /><path d="M50 170 V100 M50 100 Q30 90 40 70 Q60 60 70 80 Q80 100 50 100" fill="currentColor" fill-opacity="0.8" />
<g class="label" stroke="none" fill="currentColor" font-size="12"><text x="240" y="60">background: pale</text><text x="230" y="106">middle</text><text x="90" y="160">foreground: dark</text></g>
</svg>

## Values per plane

Give each plane its own value range: darkest in front, lighter behind, palest at the horizon. This mimics atmospheric perspective and separates the planes even before any detail. Keeping the planes on separate layers makes adjusting them easy.

## Overlap and size

Things in front **overlap** things behind; things further away are **smaller**. Use both deliberately: a tree trunk overlapping a hill, a row of fence posts shrinking into the distance. These cues work even in pure line art.
