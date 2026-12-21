# 0030 Search finds other forms of a word

`find despliegue` did not find a memory that says `despliega`, `desplegar` or `despliegues`:
the index matches words as typed (as prefixes, ignoring accents), and Spanish verbs change more
than their endings. A Windows tester asked for search by meaning; this is the cheap first step,
offline, without models or embeddings.

## A small stemmer of our own

FTS5's `porter` tokenizer is English only, and no Spanish stemmer is worth a dependency for
this. `infrastructure/src/stemmer.rs` folds accents and case and cuts one ending from a list
for Spanish and English (`-amiento`, `-acion`/`-ation`, verb endings such as `-ando`, `-ado`,
`-aron`, `-amos`, `-ar`, English `-ing`, `-ed`, `-ment`, plurals and the final `a`/`e`/`o`),
keeping at least three letters. A plain plural (`-s`, `-es`) may be followed by one more cut
(`tokens` → `token` → `tok`, `ordenes` → `orden` → `ord`). Then it undoes spelling that only
follows the ending (`despliegu-e` → `desplieg`, `busqu-e` → `busc`, `stopp-ed` → `stop`), turns
a final `y` into `i`, and reduces the last `ie` to `e` and `ue` (not after `g` or `q`) to `o`
when at least five letters remain, so `despliega` and `desplegar` meet at `despleg` and
`muestra` and `mostrar` at `mostr`. Words shorter than four letters, with digits, or with
letters outside plain Latin are only folded.

The five-letter floor keeps short stems apart (`viento` stays `vient`, not `vent` of `venta`;
`fuego` is not `fog`). Some collisions remain, as with any stemmer: `casa` and `caso` share
`cas`, `nuevo` and `nueve` share `nuev`.

## Schema 10: a second full-text index of stems

The tokenizer cannot run Rust without `unsafe`, which the workspace forbids. Instead each
connection registers a deterministic SQL function, `rustymem_stems(text)`, and a regular FTS5
table `memory_stems (name, description, body)` holds the stems, kept in step by triggers on
`memories` that call it. Migration 10 creates the table and fills it from the existing
memories, so an upgrade reindexes by itself. Restores check this index too.

Only memories get stems: credential fields are names, hosts and users, not prose.

## Ranking

`find` first runs the search as before; memories that match only through stems come after,
without repeats, up to the limit. A word that was cut must match its stem whole (`ventas` →
`vent` does not find `ventana`); a word left as it was still matches as a prefix, like typed
words. The any-word fallback, when every word finds nothing, uses both indexes the same way.

## Trade-offs

- A connection without the function (the `sqlite3` shell) cannot write memories: the triggers
  fail. rustymem itself registers it on every connection it opens.
- The stems take about as much space as the memories' text once more.
- No language detection: both lists of endings apply to every word.
