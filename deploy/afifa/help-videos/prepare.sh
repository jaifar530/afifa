#!/usr/bin/env bash
# AF-042: prepares the help videos («فيديوهات الشرح») for the web. The videos
# are never in git (the fork is public); this writes them to a folder of
# their own, which `deploy.sh <ssh-host> videos <web-dir>` then publishes.
#
#   deploy/afifa/help-videos/prepare.sh <source-dir> <web-dir>
#
# <source-dir> holds <SERIES>/<name>.mp4 with <name>.srt beside it, for
# example ST/AF-033-ST05-join.mp4. Each video whose <SERIES>/<name> is a valid
# file key (1-3 capitals, "/", then letters, digits, "_" and "-") gives, in
# <web-dir>:
#   <SERIES>/<name>.mp4  for phones: H.264 yuv420p (plays on iPhones), CRF 28,
#                        same picture size; AAC 64 kb/s mono (narration);
#                        index first ("fast start"), so playback begins at once
#   <SERIES>/<name>.vtt  the .srt as WebVTT: the Arabic subtitles track, each
#                        cue ending at 87% of the picture's height, above the
#                        title bar the guide videos carry in their bottom 10%
# The file key the catalogue uses is <SERIES>/<name>, for example
# ST/AF-033-ST05-join. A video already in <web-dir> and newer than its source
# is not encoded again. HELP_VIDEOS_CRF changes the quality (lower = larger
# files); HELP_VIDEOS_COPY=yes only rewrites the index (no re-encoding);
# HELP_VIDEOS_CUE_LINE sets the cues' place (WebVTT "line", default 87%,end;
# empty: the browser's own, at the very bottom).
# Needs ffmpeg. Git Bash on Windows is fine.
set -euo pipefail
src="${1:?usage: prepare.sh <source-dir> <web-dir>}"
out="${2:?usage: prepare.sh <source-dir> <web-dir>}"
src="${src%/}"
crf="${HELP_VIDEOS_CRF:-28}"
cue_line="${HELP_VIDEOS_CUE_LINE-87%,end}"
cue_setting="${cue_line:+ line:$cue_line}"
command -v ffmpeg >/dev/null || { echo "ffmpeg is needed" >&2; exit 1; }
[ -d "$src" ] || { echo "no such directory: $src" >&2; exit 1; }
mkdir -p "$out"
key_re='^[A-Z]{1,3}/[A-Za-z0-9][A-Za-z0-9_-]{0,119}$'

# BOM and carriage returns out, "00:00:03,001" cue times to "00:00:03.001"
# with the cue's place after them, the WEBVTT header in front. Cue numbers
# stay (valid cue identifiers).
srt_to_vtt() {
  {
    printf 'WEBVTT\n\n'
    sed -e '1s/^\xEF\xBB\xBF//' -e 's/\r$//' \
      -e "s/^\([0-9:]*\),\([0-9]\{3\}\) --> \([0-9:]*\),\([0-9]\{3\}\).*/\1.\2 --> \3.\4$cue_setting/" "$1"
  } > "$2.tmp"
  mv -f "$2.tmp" "$2"
}

n=0; skipped=0; before=0; after=0
while IFS= read -r f; do
  rel="${f#"$src"/}"
  key="${rel%.mp4}"
  if ! [[ "$key" =~ $key_re ]]; then
    echo "skipped (not a valid file key): $rel" >&2
    skipped=$((skipped + 1))
    continue
  fi
  mkdir -p "$out/${key%%/*}"
  dest="$out/$key.mp4"
  if [ ! -f "$dest" ] || [ "$f" -nt "$dest" ]; then
    if [ "${HELP_VIDEOS_COPY:-}" = yes ]; then
      ffmpeg -nostdin -v error -y -i "$f" -c copy -movflags +faststart "$dest.tmp.mp4"
    else
      ffmpeg -nostdin -v error -y -i "$f" -c:v libx264 -preset slow -crf "$crf" -pix_fmt yuv420p \
        -c:a aac -b:a 64k -ac 1 -movflags +faststart "$dest.tmp.mp4"
    fi
    mv -f "$dest.tmp.mp4" "$dest"
  fi
  if [ -f "${f%.mp4}.srt" ]; then
    srt_to_vtt "${f%.mp4}.srt" "$out/$key.vtt"
  else
    echo "no subtitles: $rel (the video plays without them)" >&2
  fi
  before=$((before + $(wc -c < "$f")))
  after=$((after + $(wc -c < "$dest")))
  n=$((n + 1))
done < <(find "$src" -mindepth 2 -maxdepth 2 -type f -name '*.mp4' | sort)
echo "prepared $n videos ($skipped skipped): $before bytes -> $after bytes, in $out"
