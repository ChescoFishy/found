#!/bin/bash
# Draw the pictures of the README that show the newest things again, and frame
# them like the others. Look at them before you commit.
set -euo pipefail
cd "$(dirname "$0")/.."
out=build/pictures
mkdir -p "$out"
(cd app && cargo build --locked --features snapshots --profile snap)
export FOUND_SNAP_BUILT=1
draw() { scripts/snap.sh --out "$PWD/$out/$1.png" --git --do wait:2500 "${@:2}" >/dev/null; }
draw window --folder Projects/orbit --size 1180x660 --both \
    --do select:benchmark.py --do key:cmd-i --do wait:900 &
window=$!
draw projects --folder Documents --size 1240x700 --both \
    --do run:Projects --do wait:400 --do select:lantern --do "run:Get Info" --do wait:900
wait "$window"
uv run --quiet --with pillow==12.0.0 python - "$out" <<'END'
import sys
from PIL import Image, ImageChops, ImageDraw, ImageFilter
SIDE, TOP, BOTTOM, ROUND = 40, 24, 64, 20
for name in ("window", "projects"):
    for look, end in (("light", ""), ("dark", "-dark")):
        shot = Image.open(f"{sys.argv[1]}/{name}-Found-{look}.png").convert("RGBA")
        w, h = shot.size
        size = (w + 2 * SIDE, h + TOP + BOTTOM)
        def shape(grow, down=0):
            mask = Image.new("L", (size[0] * 2, size[1] * 2))
            box = [2 * n for n in (SIDE - grow, TOP + down - grow, SIDE + w + grow, TOP + down + h + grow)]
            ImageDraw.Draw(mask).rounded_rectangle((box[0], box[1], box[2] - 1, box[3] - 1), 2 * (ROUND + grow), fill=255)
            return mask.resize(size, Image.LANCZOS)
        window = shape(0)
        shade = shape(0, 16).filter(ImageFilter.GaussianBlur(20)).point(lambda v: v * 0.26)
        picture = Image.new("RGBA", size)
        picture.putalpha(shade)
        line = ImageChops.subtract(shape(2), window).point(lambda v: v * 0.42)
        edge = Image.new("RGBA", size, (128, 128, 128, 0))
        edge.putalpha(line)
        picture = Image.alpha_composite(picture, edge)
        inside = Image.new("RGBA", size)
        inside.paste(shot, (SIDE, TOP))
        inside.putalpha(ImageChops.multiply(inside.getchannel("A"), window))
        picture = Image.alpha_composite(picture, inside)
        picture = picture.resize((2240, round(size[1] * 2240 / size[0])), Image.LANCZOS)
        picture.save(f"docs/pictures/{name}{end}.webp", quality=88, method=6)
END
ls -l docs/pictures
