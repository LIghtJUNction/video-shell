# Run from the repository root. The final two seconds are inverted.
read a examples/out/source.mkv
cut b a 30 90
pipe b python3 examples/invert.py
undo
redo
join film a b
frame film 100 examples/out/check.png
stats
write film examples/out/result.mp4
