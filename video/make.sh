#!/bin/bash
# Renders dist/kotha-intro.mp4. KOTHA_CUT=short makes the quick one. Needs ffmpeg, and the Lato and Noto fonts: where Ubuntu has them, or in the folder KOTHA_FONTS.
set -euo pipefail
cd "$(dirname "$0")"; out=${1:-../dist/kotha-intro.mp4}; work=$(mktemp -d); trap 'rm -rf "$work"' EXIT
cargo build --release 2>/dev/null; bin=${CARGO_TARGET_DIR:-target}/release
"$bin/music" "$work/music.s16" & jobs=($!)
parts=6; total=$("$bin/film" length); size=$((total / parts))
for p in $(seq 0 $((parts - 1))); do
  to=$(( (p + 1) * size )); [ $p = $((parts - 1)) ] && to=$total
  "$bin/film" $((p * size))-$to | ffmpeg -loglevel error -y -f rawvideo -pix_fmt rgb24 -s 1920x1080 -r 60 -i - -c:v libx264 -preset medium -tune film -threads 2 -crf 20 -pix_fmt yuv420p -colorspace bt709 -color_primaries bt709 -color_trc bt709 -vf scale=out_color_matrix=bt709 "$work/$p.mp4" & jobs+=($!)
  echo "file '$work/$p.mp4'" >> "$work/list"
done
for j in "${jobs[@]}"; do wait "$j"; done
ffmpeg -loglevel error -y -f concat -safe 0 -i "$work/list" -f s16le -ar 48000 -ac 2 -i "$work/music.s16" -c:v copy -c:a aac -b:a 224k -af loudnorm=I=-17:TP=-1.5:LRA=11 -ar 48000 -shortest -movflags +faststart "$out"
# A light one for chat apps.
ffmpeg -loglevel error -y -i "$out" -vf "fps=30,scale=1280:-2" -c:v libx264 -preset medium -crf 25 -pix_fmt yuv420p -c:a aac -b:a 128k -movflags +faststart "${out%.mp4}-small.mp4"
