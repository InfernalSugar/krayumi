# @krayumi/ui

The Krayumi design system ("Studio Pop, Bento"), shared by the website (the private Krayumi-Web repo)
and the app (`apps/studio`, planned):

- `@krayumi/ui/theme.css`: colour, type and shape tokens (`--pp-*`) and the fonts.
  Import it once at the app's root.
- `Button.svelte`, `Logo.svelte`, `Tile.svelte`.

Components ship as Svelte source; each app compiles them. Website-only parts (the
site header, sign-in cards) stay in the website repo.
