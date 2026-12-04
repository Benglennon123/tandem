# Bangs

- `ddg-bangs.tsv.gz`: [DuckDuckGo's bang list](https://duckduckgo.com/bangs), one bang per line: trigger with its `!`, name, domain and URL template, separated by tabs. `{{{s}}}` marks where the search goes. The file starts with its source URL and the date it was fetched.

The command bar reads it, so `!npm serde` goes straight to npm with no round trip through DuckDuckGo. tandem's own bangs in `src/model/command/bang/table.rs` win over a DuckDuckGo bang with the same trigger, so `!rs` stays docs.rs.

The file is gzipped so the repository stays small: `gzip -dc ddg-bangs.tsv.gz | less` reads it. `just bangs` fetches it again.

## Credits

- The bangs are [DuckDuckGo](https://duckduckgo.com/)'s, collected from its users' submissions. Thank you to DuckDuckGo and everyone who added one.
- Keeping the whole list in the browser, so a bang resolves locally, comes from Theo Browne's [unduck](https://github.com/T3-Content/unduck). tandem uses the idea, not unduck's code.

DuckDuckGo publishes the list but states no license for it. Check its terms before the repository goes public.
