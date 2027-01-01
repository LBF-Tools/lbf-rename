# Changelog

## 0.1.2 — 2027-01-01

- Fixed: `{w}` and `{h}` were swapped for turned photos (most portrait photos from phones), and empty for pictures with a path of
  more than 260 characters.
- "Undo" can no longer bring back an older batch when the note about the last one could not be written at first; the notes for
  undoing and for repairing a batch that was cut off survive a power cut.
- Settings survive a power cut; a damaged settings file is kept as `….toml.broken`; and when another program holds the file at
  the start, it is no longer replaced by the standard settings.

## 0.1.1 — 2026-12-30

- Fixed: files added from Explorer while a dialog was open were ignored; they are added as soon as it is closed.

## 0.1.0 — 2026-12-30

- Rule pipeline: transliteration (lbf-text), find/replace (text or regex-lite), remove first/last, tidy spaces, case, before/after with tokens ({date}, {date:jalali}, {taken}, {size}, {w}, {h}, {parent}, {name}), numbering, extension.
- Live preview with validation and conflict detection; two-phase rename via temporary names (swaps, case-only), rollback, undo journal; long paths.
- Explorer verb "Rename with LBF Rename" (multi-selection batched), drag and drop, English and Persian UI.
- Not yet: Han to pinyin, audio tags, presets, rename from CSV.
- Checked before the first release (2026-12-28), fixed: ignoring case could crash with letters such as İ; a failed step
  could leave a file under a temporary name; folders can be renamed together with files inside them, and undone; clashes
  with items that keep their name are shown beforehand; `{date}` uses local time; folders get no extension; a broken
  regular expression switches renaming off; Persian digits work in the number fields; problems are described in Persian too.
- A rename cut off by a power failure is repaired at the next start.
- 5,000 files: 20 ms per keystroke (was 1.3 s); files are renamed in one step unless names are swapped.
