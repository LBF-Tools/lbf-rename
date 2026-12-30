app-title = LBF Rename
verb = Rename with LBF Rename
add-files = Add files…
add-folder = Add folder…
clear = Clear
undo = Undo last rename
apply = Rename
find = Find
replace = Replace with
prefix = Before
suffix = After
start = Start
step = Step
digits = Digits
separator = Sep.
remove-first = Remove first
remove-last = last
new-ext = Extension
regex = Regex
match-case = Match case
translit = Persian/Cyrillic/Greek → Latin
numbers = Numbers
number-end = at the end
trim = Tidy spaces
ext-lower = lower-case
case-keep = Case: keep
case-lower = lowercase
case-upper = UPPERCASE
case-title = Title Case
case-sentence = Sentence case
hint = Tokens for Before/After: {"{"}date{"}"} {"{"}date:jalali{"}"} (file date), {"{"}taken{"}"} (photo date), {"{"}size{"}"} or {"{"}w{"}"}, {"{"}h{"}"} (image size), {"{"}parent{"}"}, {"{"}name{"}"}. Drop files on the window.
col-old = Current name
col-new = New name
col-status = Status
col-folder = Folder
st-ok = Will rename
st-same = Unchanged
st-conflict = Name conflict
summary = { $total } items · { $ok } will be renamed · { $bad } problems
bad-regex = The regular expression is not valid.
confirm = { $n ->
    [one] Rename 1 item?
   *[other] Rename { $count } items?
}
done = { $n ->
    [one] Renamed 1 item. “Undo last rename” puts it back.
   *[other] Renamed { $count } items. “Undo last rename” puts them back.
}
done-errors = Renamed { $count } items; { $errors } could not be renamed:
undone = { $n ->
    [one] Restored 1 name.
   *[other] Restored { $count } names.
}
undo-errors = { $count } items could not be restored (they may have been moved or renamed since).
integrate = Add “Rename with LBF Rename” to Explorer's right-click menu
bad-empty = No name left
bad-long = Name too long
bad-character = Character not allowed
bad-end = Ends with a dot or space
bad-reserved = Name reserved by Windows
repaired = { $n ->
    [one] The last rename was interrupted. 1 item has its old name again.
   *[other] The last rename was interrupted. { $count } items have their old names again.
}
