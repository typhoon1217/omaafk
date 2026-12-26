#!/bin/sh
# 렌더한 프레임을 끊김 없이 반복되는 영상으로 만든다.
#   make-loop.sh FRAMES_DIR OUT.mp4 [FPS] [OVERLAP_FRAMES]
# 마지막 OVERLAP 프레임을 처음 OVERLAP 프레임에 서서히 겹쳐서, 끝에서 처음으로 넘어갈 때 이음새가 없다.
set -eu
dir=$1 out=$2 fps=${3:-30} ov=${4:-30}
n=$(ls "$dir"/*.png | wc -l)
len=$((n - ov))
first=$(ls "$dir"/*.png | head -1 | sed 's/.*_\([0-9]*\)\.png/\1/')
ffmpeg -y -loglevel error -framerate "$fps" -start_number "$first" -i "$dir/f_%04d.png" -filter_complex "
  [0:v]split=3[a][b][c];
  [a]trim=start_frame=0:end_frame=$ov,setpts=PTS-STARTPTS[head];
  [b]trim=start_frame=$ov:end_frame=$len,setpts=PTS-STARTPTS[body];
  [c]trim=start_frame=$len:end_frame=$n,setpts=PTS-STARTPTS[tail];
  [tail][head]blend=all_expr='A*(1-N/$ov)+B*(N/$ov)'[seam];
  [seam][body]concat=n=2:v=1[loop];
  [loop]scale=1920:1080:flags=lanczos,format=yuv420p[v]" \
  -map "[v]" -c:v libx265 -preset slow -crf 24 -tag:v hvc1 -x265-params log-level=error -movflags +faststart "$out"
echo "$out: $((len)) frames, $(du -h "$out" | cut -f1)"
