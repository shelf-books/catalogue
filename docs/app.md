# Catalogues the Android app depends on

dl.shlf.bid stores only the newest catalogue. It streams all others from their GitHub release,
under the same `dl.shlf.bid/catalogue-<date>/`, so **the GitHub releases must stay** as long as
an app version needs them:

| Release | Needed by |
| --- | --- |
| `catalogue-2026-12-03-1` | app 1.8.0, which is built with it (`catalogueRelease` in `app/build.gradle.kts`) |
| `catalogue-2026-12-12`, `catalogue-2026-12-13`, `catalogue-2026-12-13-4` | app 1.8.0, which updates from `dl.shlf.bid/catalogue/`: that is `2026-12-13-4`, whose `manifest.json` also names packs of the other two |
| `catalogue-2026-12-23` | app 1.9.0, which is built with it |
| the newest | the website, the crawler and the next app |

- Apps up to 1.7.0 read the releases of `shelf-books/android` on GitHub, not `dl.shlf.bid`.
  They are built with `2026-09-18`, `2026-10-07`, `2026-10-10`, `2026-10-17`, `2026-10-31`,
  `2026-11-03`, `2026-11-17-1` and `2026-11-25`.
- Before deleting a release on GitHub, look for its name in the `url`s of every kept `manifest.json`.
- A new app version adds the release it is built with, here and to the step "Ranks of the
  releases apps still use" in `scripts/build.sh`.
- `dl.shlf.bid/catalogue/` stays on `2026-12-13-4` until most people use 1.9.0: 1.8.0 deletes
  downloaded packs a manifest lacks, like `nonfiction`, and does not know the packs that
  replace it. Once it moves on, the three December releases can go.
