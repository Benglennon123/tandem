# Filter lists

- `easylist.txt.gz`: [EasyList](https://easylist.to/), ads.
- `easyprivacy.txt.gz`: [EasyPrivacy](https://easylist.to/), trackers.

Both are by the EasyList authors, and tandem uses them under the [Creative Commons Attribution-ShareAlike 3.0](https://easylist.to/pages/licence.html) license, one of their two. Each file starts with its source URL and the date it was fetched. They are gzipped so the repository stays small: `gzip -dc easylist.txt.gz | less` reads one.

Future work: each refresh adds about 1.2 MB to the repository's history. ADR 0045 notes the plan to fetch them at run time or at release time instead.

`just adblock-lists` fetches them again. `build.rs` compiles them into the app. See `docs/adr/0045-built-in-ad-and-tracker-blocking.md`.
