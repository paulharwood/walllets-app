# Icon Font Build

Custom 37-icon subset of [Phosphor Light](https://phosphoricons.com/) (MIT license).

## Prerequisites

- Node.js (for `npx fantasticon`)

## Regenerate

From this directory:

```sh
npx fantasticon src -o . -n phosphor-light \
  --font-types ttf \
  --asset-types json \
  --normalize --font-height 1000
```

Then copy the output into the fonts directory:

```sh
cp phosphor-light.ttf ../fonts/phosphor-light.ttf
```

Codepoint mapping is in `phosphor-light.json`. Update `src/icons.rs` if codepoints change.

## Adding icons

1. Download the Phosphor Light SVG from `https://raw.githubusercontent.com/phosphor-icons/core/main/assets/light/{name}-light.svg`
2. Save as `src/{name}.svg` (drop the `-light` suffix)
3. Regenerate the font
4. Add the new constant to `src/icons.rs` using the codepoint from `phosphor-light.json`

## Current subset

See `src/icons.rs` for the full list of icons and their codepoints.
