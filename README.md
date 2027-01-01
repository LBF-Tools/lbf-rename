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

## Install

Portable: download the zip from [Releases](https://github.com/LBF-Tools/lbf-rename/releases), extract it anywhere and run
`lbfrename.exe`. The program is not signed yet, so Windows SmartScreen may warn on first start; `SHA256SUMS` on the release
page lets you check the download.

## Uninstall

1. Untick **Add “Rename with LBF Rename” to Explorer's right-click menu** if it is ticked.
2. Close the program and delete the folder you extracted it to.
3. To delete your settings and data too, delete `%APPDATA%\LBF\rename` and `%LOCALAPPDATA%\LBF\rename`, as far as they exist.

With a file named `portable` next to the program, its data is in the `data` folder there instead. Preferences shared by all LBF
tools are in `%APPDATA%\LBF\common.toml`.

[Code signing policy](https://github.com/LBF-Tools/.github/blob/main/CODE_SIGNING.md) · [Privacy](https://github.com/LBF-Tools/.github/blob/main/PRIVACY.md)

MIT License.
