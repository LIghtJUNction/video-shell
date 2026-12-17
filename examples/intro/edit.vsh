# Work in the directory containing the reels, mix.wav and the external filter.
read a open.mkv 30 90
pipe a python3 heart.py
undo
frame a 21 undo.png
redo
frame a 21 redo.png
stats
read opening open.mkv
read demonstration take.mkv
read joke reaction.mkv
read credits release.mkv
read ending sign.mkv
cut beginning opening 0 489
cut replay a 0 60
join film beginning demonstration replay joke credits a ending
audio film mix.wav
stats
write film video-shell.mp4
