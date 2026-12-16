#!/usr/bin/env bash
# AF-042: checks help-videos/prepare.sh and `deploy.sh <host> videos <dir>`
# without a server.
#
#   - prepare.sh: a 2-second test clip comes out as H.264/AAC with its index
#     first, its .srt (BOM, CRLF, comma times) as WebVTT with each cue above
#     the videos' title bar, names that are not
#     file keys are skipped, and a second run does not encode again;
#   - videos: with a stub ssh that runs the remote script here, the files land
#     in $APP_DIR/help-videos, readable, a file already there is replaced and
#     one not sent is kept, nothing calls docker, and an empty folder is refused.
#
#   deploy/afifa/tests/help-videos.sh      (Git Bash on Windows is fine; needs ffmpeg)
# Exit status: 0 when every check passes.

set -euo pipefail

here=$(cd "$(dirname "$0")" && pwd)
prepare="$here/../help-videos/prepare.sh"
deploy="$here/../deploy.sh"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
fail=0
check() { if eval "$2"; then echo "ok   $1"; else echo "FAIL $1"; fail=1; fi; }

# ---- prepare.sh
mkdir -p "$work/src/ST" "$work/src/lower" "$work/web"
ffmpeg -nostdin -v error -f lavfi -i testsrc=size=320x240:rate=30 -f lavfi -i sine=frequency=440 \
  -t 2 -c:v libx264 -pix_fmt yuv444p -c:a aac "$work/src/ST/AF-033-ST99-test.mp4"
printf '\xEF\xBB\xBF1\r\n00:00:00,500 --> 00:00:01,250\r\n\xE2\x80\x8F\xD9\x86\xD8\xB5\r\n\r\n2\r\n00:00:01,300 --> 00:00:01,900\r\nسطر\r\n' \
  > "$work/src/ST/AF-033-ST99-test.srt"
cp "$work/src/ST/AF-033-ST99-test.mp4" "$work/src/ST/bad name.mp4"
cp "$work/src/ST/AF-033-ST99-test.mp4" "$work/src/lower/x.mp4"
bash "$prepare" "$work/src" "$work/web" > "$work/prepare.out" 2> "$work/prepare.err"

out="$work/web/ST/AF-033-ST99-test"
check "video written" "[ -s '$out.mp4' ]"
streams=$(ffprobe -v error -show_entries stream=codec_name,pix_fmt,channels -of csv=p=0 "$out.mp4" | tr '\n' ' ')
check "H.264 yuv420p and mono AAC ($streams)" "[[ '$streams' == *'h264,yuv420p'* && '$streams' == *'aac,1'* ]]"
moov=$(grep -abo moov "$out.mp4" | head -1 | cut -d: -f1)
mdat=$(grep -abo mdat "$out.mp4" | head -1 | cut -d: -f1)
check "index before the media (fast start)" "[ '$moov' -lt '$mdat' ]"
expected=$'WEBVTT\n\n1\n00:00:00.500 --> 00:00:01.250 line:87%,end\n\xE2\x80\x8F\xD9\x86\xD8\xB5\n\n2\n00:00:01.300 --> 00:00:01.900 line:87%,end\nسطر'
check "subtitles as WebVTT" "[ \"\$(cat '$out.vtt')\" = \"\$expected\" ]"
check "names that are not file keys are skipped" "[ ! -e '$work/web/ST/bad name.mp4' ] && [ ! -e '$work/web/lower' ] && [ \$(grep -c skipped '$work/prepare.err') = 2 ]"
check "no temporary files left" "[ -z \"\$(find '$work/web' -name '*.tmp*')\" ]"
before=$(stat -c %Y "$out.mp4")
sleep 1
bash "$prepare" "$work/src" "$work/web" > /dev/null 2>&1
check "a second run keeps a prepared video" "[ \"\$(stat -c %Y '$out.mp4')\" = '$before' ]"

# ---- deploy.sh <host> videos <dir>
mkdir -p "$work/bin" "$work/app/scripts" "$work/app/help-videos/ST" "$work/app/help-videos/P"
cat > "$work/bin/ssh" <<'STUB'
#!/usr/bin/env bash
# ssh -o BatchMode=yes <host> <script>: run the script here.
echo "ssh $3" >> "$CALLS"
exec bash -c "${@: -1}"
STUB
cat > "$work/bin/docker" <<'STUB'
#!/usr/bin/env bash
echo "docker $*" >> "$CALLS"
STUB
printf '#!/usr/bin/env bash\necho status\n' > "$work/app/scripts/status.sh"
chmod +x "$work/bin/ssh" "$work/bin/docker" "$work/app/scripts/status.sh"
echo old > "$work/app/help-videos/ST/AF-033-ST99-test.mp4"
echo kept > "$work/app/help-videos/P/AF-033-P98-old.mp4"
export CALLS="$work/calls"
: > "$CALLS"
PATH="$work/bin:$PATH" APP_DIR="$work/app" bash "$deploy" testhost videos "$work/web" > "$work/deploy.out" 2>&1 || { cat "$work/deploy.out"; fail=1; }
check "the video and its subtitles are on the server" "cmp -s '$out.mp4' '$work/app/help-videos/ST/AF-033-ST99-test.mp4' && cmp -s '$out.vtt' '$work/app/help-videos/ST/AF-033-ST99-test.vtt'"
check "a video not sent is kept" "[ \"\$(cat '$work/app/help-videos/P/AF-033-P98-old.mp4')\" = kept ]"
check "the incoming folder is gone" "[ ! -e '$work/app/.help-videos-incoming' ]"
check "nothing calls docker (nothing restarts)" "! grep -q '^docker' '$CALLS'"
check "the summary counts the videos" "grep -q 'on the server: 2 videos, 1 subtitle files' '$work/deploy.out'"
mkdir -p "$work/empty"
if PATH="$work/bin:$PATH" APP_DIR="$work/app" bash "$deploy" testhost videos "$work/empty" > "$work/empty.out" 2>&1; then
  echo "FAIL an empty folder is refused"; fail=1
else
  check "an empty folder is refused" "grep -q REFUSING '$work/empty.out'"
fi

exit "$fail"
