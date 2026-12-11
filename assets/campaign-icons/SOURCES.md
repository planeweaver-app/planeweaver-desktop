# Campaign icon sources

The ten preset marks are from **Tabler Icons 3.57.0**, outline collection,
licence **MIT**. Each file is upstream's SVG, byte for byte, fetched from the
pinned release and verified against the checksum below. Nothing in this
directory is drawn, traced, outpainted or generated: `tools/dev/vendor-campaign-icons.py`
copies the files and refuses a checksum that does not match.

- Set: [Tabler Icons](https://tabler.io/icons)
- Package: [`@tabler/icons` 3.57.0](https://www.npmjs.com/package/@tabler/icons/v/3.57.0)
- Collection: `outline` (`tabler` in Iconify)
- Licence: [MIT](https://github.com/tabler/tabler-icons/blob/v3.57.0/LICENSE),
  copyright Tabler
- Grid: 24 × 24, `fill="none"`, `stroke="currentColor"`, `stroke-width="2"`,
  round caps and joins
- Vendoring lock: [`sources.json`](sources.json); rerun
  `python3 tools/dev/vendor-campaign-icons.py --check` for an offline check

| Preset | Icon | File | Licence | Upstream URL | SHA-256 |
| --- | --- | --- | --- | --- | --- |
| Tower | `tower` | [`tower.svg`](tower.svg) | MIT | [Tabler](https://cdn.jsdelivr.net/npm/@tabler/icons@3.57.0/icons/outline/tower.svg) | `ac36b9ffeed1cac4a83abef865bb579ee5f5689b192e0f8d7a885b2e07d1c978` |
| Book | `book` | [`book.svg`](book.svg) | MIT | [Tabler](https://cdn.jsdelivr.net/npm/@tabler/icons@3.57.0/icons/outline/book.svg) | `4dabc6cd2e625790912e4e77d39488fdb9a13a7bd18f87e0b50c45f4f5d10dd5` |
| Skull | `skull` | [`skull.svg`](skull.svg) | MIT | [Tabler](https://cdn.jsdelivr.net/npm/@tabler/icons@3.57.0/icons/outline/skull.svg) | `19f9385a6b0077e4824a11d29f67963c0fa3371e6839b55afccb82437f01a629` |
| Tree | `tree` | [`tree.svg`](tree.svg) | MIT | [Tabler](https://cdn.jsdelivr.net/npm/@tabler/icons@3.57.0/icons/outline/tree.svg) | `d4b368649d2b652544c5ae5f06cab2e1f73b40d5c1b763068810119722893acf` |
| Eye | `eye` | [`eye.svg`](eye.svg) | MIT | [Tabler](https://cdn.jsdelivr.net/npm/@tabler/icons@3.57.0/icons/outline/eye.svg) | `d74739aaa5c3e99e9b6519cd70089e550593b9495d39ac586de601c49ceaa9a6` |
| Star | `star` | [`star.svg`](star.svg) | MIT | [Tabler](https://cdn.jsdelivr.net/npm/@tabler/icons@3.57.0/icons/outline/star.svg) | `9903f4359966f48225710d78088db8fdfbc30eb82596a4bb28bc49b56399465d` |
| Die | `dice-5` | [`die.svg`](die.svg) | MIT | [Tabler](https://cdn.jsdelivr.net/npm/@tabler/icons@3.57.0/icons/outline/dice-5.svg) | `c41ad467fafc70e3a211a9efcf49b4f8a348f8fc1bc5313f5536273e1584fe3b` |
| Flame | `flame` | [`flame.svg`](flame.svg) | MIT | [Tabler](https://cdn.jsdelivr.net/npm/@tabler/icons@3.57.0/icons/outline/flame.svg) | `79132f59cc962ad34e7cc863def86b8b1e425058dc80dd10dd231b2c02379b5e` |
| Shield | `shield` | [`shield.svg`](shield.svg) | MIT | [Tabler](https://cdn.jsdelivr.net/npm/@tabler/icons@3.57.0/icons/outline/shield.svg) | `8f144d67b902fd2084d4a8dc2f8fd1f6264180ed65fa5d1537b0b6a0019ccbb8` |
| Map | `map` | [`map.svg`](map.svg) | MIT | [Tabler](https://cdn.jsdelivr.net/npm/@tabler/icons@3.57.0/icons/outline/map.svg) | `9906d1550ddd40ec75d282869966c0c5dfa5776f5f17bd99ef486a2f6b2f7329` |

To move to another Tabler release, edit the version and URLs in
`sources.json`, run the script once, and commit the new SVGs and checksums
together. A normal run needs a network; the build and
the app never do, because the SVG bytes are committed.
