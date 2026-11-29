# Website gallery images

These are placeholders. Replace them with your own pictures whenever you like.

| File | Where it shows | Suggested size |
|---|---|---|
| `hero.svg` | Big picture under the first headline (`index.html`, `.mx-stage`) | 1600 x 1000 |
| `shot-1.svg` ... `shot-4.svg` | The four cards of the sliding gallery (`index.html`, `.mx-rail`) | 1600 x 1000, shown at 4:5 and cropped to fit |

How to swap one:

1. Put your picture here, for example `shot-1.webp` (PNG, JPG, WebP, AVIF and SVG all work).
2. In `index.html` change the `src` of that `<img>` (search for `assets/gallery/`), or save your file under the
   same name as the placeholder and nothing else needs to change.
3. Change the `alt` text so it describes your picture, and the `<figcaption>` title and text of the card.

Keep every picture under about 400 KB. The pictures load lazily, except `hero.svg`, which is the first one people see.
Only use pictures you have the right to publish: this folder is part of the public website.
