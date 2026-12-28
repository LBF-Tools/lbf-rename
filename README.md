# LBF Rename

**Rename many files at once, safely** — part of [LBF Tools](https://github.com/LBF-Tools).

[فارسی](README.fa.md)

Add files (buttons, drag and drop, or **Rename with LBF Rename** in Explorer's menu), set rules, and watch the new names
update live. Problems are shown before anything happens.

- **Rules:** find & replace (plain or regular expression, case-sensitive or not), remove first/last N characters, tidy
  spaces, case (lower, UPPER, Title, Sentence), text before/after, numbering (start, step, digits, separator, front or
  end), new extension / lower-case extension, and **transliteration** of Persian/Arabic, Cyrillic and Greek to Latin.
- **Tokens:** `{date}` and `{date:jalali}` (file date), `{taken}` (photo date from EXIF), `{size}` / `{w}` / `{h}`
  (image size), `{parent}` (folder name), `{name}`.
- **Safe:** invalid names, duplicates and existing files are flagged and skipped; swaps (a↔b) and case-only renames work;
  failures are rolled back; **Undo last rename** puts everything back. Long paths are supported.

MIT License.
