"""Pixel art for the OpenCode avatar (D42): a grey raccoon in OpenCode's black, white and grey,
built like the cat and the owl (big head, small body). Public, original shapes only.

  python3 design/opencode_pixel.py            # print the <g display="{{is_opencode}}"> block
  python3 design/opencode_pixel.py --png out.png   # preview sheet (needs pillow)

Shapes are drawn as filled colours; the dark outline is added around everything automatically.
The accent ({{trim}}) is inside the ears. Personal wears a teal scarf, Work a purple tie.
"""
import sys

W, H = 28, 34
INK = '#2B2340'
FUR, FUR_LIGHT, FUR_SHADE = '#B4B0BA', '#D6D3DB', '#8A8692'
MASK, PAW = '#3A3641', '#55515E'
WHITE = '#F4F2F6'
EYE = '#F4F2F6'
CREAM = '#FFF0E0'
TRIM = '{{trim}}'
TRIM_PREVIEW = '#2DC4CA'
CONF = ['#FFC93C', '#4E90FF', '#FF6FA8', '#9BD82E']


class Canvas:
    def __init__(self):
        self.px = {}        # (x, y) -> colour, the filled art

    def rect(self, x, y, w, h, c):
        for yy in range(y, y + h):
            for xx in range(x, x + w):
                if 0 <= xx < W and 0 <= yy < H:
                    self.px[(xx, yy)] = c

    def dot(self, x, y, c):
        self.rect(x, y, 1, 1, c)

    def clear(self, x, y):
        self.px.pop((x, y), None)


def tail(c, dy=0, sway=0):
    """A bushy ringed tail curling up on the left, behind the body; dark tip."""
    pts = [(7, 29), (6, 28), (5, 27), (4, 26), (3, 25), (3, 24), (3, 23), (3 + sway, 22), (3 + sway, 21)]
    for i, (x, y) in enumerate(pts):
        ring = MASK if (i // 2) % 2 == 1 or i == len(pts) - 1 else FUR
        c.rect(x - 1, y + dy, 3, 1, ring)


def raccoon(c, dy=0, eyes='open', arms=('side', 'side'), legs='stand', outfit='personal', mouth='smile'):
    """Head x 5..22, rows 9..22 (+dy); body x 8..19 below it; paws on row 31."""
    T = 9 + dy
    # ears: round, accent inside
    for ex in (5, 19):
        c.rect(ex, T - 3, 4, 3, FUR)
        c.clear(ex, T - 3); c.clear(ex + 3, T - 3)
        c.rect(ex + 1, T - 2, 2, 2, TRIM)
    # head: rounded block, lit top, shaded right side and chin
    c.rect(5, T, 18, 14, FUR)
    for (x, y) in ((5, T), (22, T), (5, T + 13), (22, T + 13)):
        c.clear(x, y)
    c.rect(6, T, 16, 1, FUR_LIGHT)
    c.rect(22, T + 1, 1, 12, FUR_SHADE)
    # cheek fluff pokes out at the sides
    c.rect(4, T + 9, 1, 2, WHITE); c.rect(23, T + 9, 1, 2, WHITE)
    # dark stripe down the forehead
    c.rect(13, T, 2, 4, FUR_SHADE)
    # white brows above the mask
    c.rect(7, T + 3, 5, 1, WHITE); c.rect(16, T + 3, 5, 1, WHITE)
    # the bandit mask: two patches that droop toward the cheeks, joined by the forehead stripe
    for dx, row in enumerate(((8, 5), (7, 6), (6, 7), (5, 6), (5, 4))):
        x0, w = row
        c.rect(x0, T + 4 + dx, w, 1, MASK)
        c.rect(28 - x0 - w, T + 4 + dx, w, 1, MASK)
    c.rect(13, T + 3, 2, 2, MASK)
    # white muzzle, black nose
    c.rect(10, T + 8, 8, 4, WHITE)
    c.rect(11, T + 12, 6, 1, WHITE)
    c.rect(12, T + 5, 4, 3, WHITE)
    c.rect(13, T + 7, 2, 1, INK)
    if mouth == 'open':
        c.rect(12, T + 9, 4, 2, '#8A2340'); c.rect(13, T + 10, 2, 1, '#E0527E')
    else:
        c.dot(12, T + 8, INK); c.dot(15, T + 8, INK)
        c.dot(13, T + 9, INK); c.dot(14, T + 9, INK)
    # eyes in the mask
    for ex in (8, 17):
        y = T + 5
        if eyes == 'open':
            c.rect(ex, y, 2, 2, EYE); c.dot(ex + 1, y + 1, INK)
        elif eyes == 'look':                    # glancing at the laptop
            c.rect(ex, y, 2, 2, EYE); c.dot(ex + 1, y + 1, INK); c.dot(ex, y + 1, INK)
        elif eyes == 'blink':
            c.rect(ex, y + 1, 2, 1, EYE)
        elif eyes == 'wide':
            c.rect(ex, y - 1, 2, 3, EYE); c.dot(ex + 1, y + 1, INK); c.dot(ex, y + 1, INK)
        elif eyes == 'happy':                   # ^ ^
            c.dot(ex - 1, y + 1, EYE); c.rect(ex, y, 2, 1, EYE); c.dot(ex + 2, y + 1, EYE)
    # body
    B = T + 14
    c.rect(8, B, 12, 8, FUR)
    c.rect(19, B, 1, 8, FUR_SHADE)
    c.rect(10, B + 1, 8, 7, CREAM)
    # outfit at the neck
    if outfit == 'personal':
        c.rect(8, B, 12, 1, '#2DC4CA')
        c.rect(12, B + 1, 3, 1, '#2DC4CA')
        c.dot(13, B + 1, '#FFE08A')
    else:
        c.rect(10, B, 8, 1, '#FFFFFF')
        c.rect(13, B + 1, 2, 1, '#5A35D8')
        c.rect(13, B + 2, 2, 2, '#7B4DFF')
    # feet: dark paws
    if legs == 'stand':
        c.rect(9, B + 8, 3, 1, PAW); c.rect(16, B + 8, 3, 1, PAW)
    elif legs == 'tuck':                        # mid-hop: paws pulled up
        c.rect(9, B + 7, 3, 1, PAW); c.rect(16, B + 7, 3, 1, PAW)
    # arms: fur arm ending in a dark paw
    for side, pose in zip(('l', 'r'), arms):
        ax = 6 if side == 'l' else 20
        if pose == 'side':
            c.rect(ax, B + 2, 2, 3, FUR); c.rect(ax, B + 5, 2, 1, PAW)
        elif pose == 'hold':                    # forward, holding something
            c.rect(ax, B + 2, 2, 2, FUR); c.rect(ax + (1 if side == 'r' else -1), B + 4, 2, 1, PAW)
        elif pose == 'type':
            c.rect(ax, B + 2, 2, 2, FUR); c.rect(ax + (1 if side == 'l' else -1), B + 4, 2, 2, PAW)
        elif pose == 'type2':
            c.rect(ax, B + 2, 2, 2, FUR); c.rect(ax + (1 if side == 'l' else -1), B + 4, 2, 1, PAW)
        elif pose == 'up':                      # raised beside the head
            x = 3 if side == 'l' else 23
            c.rect(x, T + 6, 2, 6, FUR); c.rect(x, T + 5, 2, 1, PAW)
        elif pose == 'wave':
            x = 3 if side == 'l' else 23
            x += -1 if side == 'l' else 1
            c.rect(x, T + 4, 2, 6, FUR); c.rect(x, T + 3, 2, 1, PAW)


def mug(c, dy=0, steam=0):
    """Mug held in the right paw (for idle)."""
    y = 26 + dy
    c.rect(21, y - 2, 4, 4, '#E8743B')
    c.rect(21, y - 2, 4, 1, '#4A2A18')
    c.dot(25, y - 1, '#B4532A'); c.dot(25, y, '#B4532A')
    c.dot(22 + steam, y - 4, '#A9B4C2')
    c.dot(23 + (1 - steam), y - 5, '#A9B4C2')


def laptop(c):
    c.rect(9, 27, 10, 2, '#C9C1E6')
    c.rect(9, 29, 10, 1, '#8F84B8')
    c.rect(7, 30, 14, 1, '#8F84B8')
    c.rect(6, 31, 16, 1, '#6A5F96')


def outline(c):
    filled = set(c.px)
    out = set()
    for (x, y) in filled:
        for dx, dy in ((1, 0), (-1, 0), (0, 1), (0, -1)):
            p = (x + dx, y + dy)
            if p not in filled and 0 <= p[0] < W and 0 <= p[1] < H:
                out.add(p)
    return out


def frame(mood, outfit, n):
    c = Canvas()
    conf = {}
    if mood == 'idle':
        tail(c, sway=n)
        raccoon(c, dy=n, eyes='blink', arms=('side', 'hold'), outfit=outfit)
        mug(c, dy=n, steam=n)
    elif mood == 'rest':                        # idle without the mug: napping, watering
        tail(c, sway=n)
        raccoon(c, dy=n, eyes='blink', arms=('side', 'side'), outfit=outfit)
    elif mood == 'working':
        tail(c, sway=n)
        raccoon(c, eyes='look', arms=('type', 'type2') if n == 0 else ('type2', 'type'), outfit=outfit)
        laptop(c)
        for x in ((8, 18) if n == 0 else (9, 17)):
            c.rect(x, 29, 2, 1, PAW)
    elif mood == 'needs':
        tail(c)
        raccoon(c, eyes='wide', arms=('side', 'up' if n == 0 else 'wave'), outfit=outfit, mouth='open')
    elif mood == 'done':
        if n == 0:
            tail(c)
            raccoon(c, eyes='happy', arms=('up', 'up'), outfit=outfit, mouth='open')
            conf = {(2, 2): 0, (24, 1): 1, (13, 0): 2, (0, 12): 3}
        else:
            tail(c, dy=-4, sway=1)
            raccoon(c, dy=-4, eyes='happy', arms=('up', 'up'), legs='tuck', outfit=outfit, mouth='open')
            conf = {(1, 0): 1, (25, 0): 0, (26, 12): 2, (0, 16): 3}
    ink = outline(c) | {p for p, col in c.px.items() if col == INK}
    layers = {}
    for p in ink:
        layers.setdefault(INK, set()).add(p)
    for p, col in c.px.items():
        if col != INK:
            layers.setdefault(col, set()).add(p)
    for (x, y), i in conf.items():
        for dx in (0, 1):
            for dy in (0, 1):
                layers.setdefault(CONF[i], set()).add((x + dx, y + dy))
    return layers


def runs(points):
    d = []
    for y in sorted({p[1] for p in points}):
        xs = sorted(p[0] for p in points if p[1] == y)
        s = prev = xs[0]
        for x in xs[1:] + [None]:
            if x is not None and x == prev + 1:
                prev = x
                continue
            w = prev - s + 1
            d.append(f'M{s} {y}h{w}v1h-{w}z')
            if x is not None:
                s = prev = x
    return ''.join(d)


def paths(layers):
    order = [INK] + [k for k in layers if k != INK]
    return '\n'.join(f'<path fill="{k}" d="{runs(layers[k])}"></path>' for k in order if layers.get(k))


DUR = {'idle': '1.8s', 'rest': '1.8s', 'working': '0.36s', 'needs': '0.6s', 'done': '0.56s'}
FLAG = {'idle': 'f_idle', 'rest': 'f_rest', 'working': 'f_working', 'needs': 'f_needs', 'done': 'f_done'}


def block():
    out = ['<g display="{{is_opencode}}">']
    for mood in DUR:
        out.append(f'<g display="{{{{{FLAG[mood]}}}}}">')
        for n, (vals, op) in enumerate((('1;0;0', 1), ('0;1;1', 0))):
            out.append(f'<g opacity="{op}"><animate attributeName="opacity" calcMode="discrete" values="{vals}" keyTimes="0;0.5;1" dur="{DUR[mood]}" repeatCount="indefinite"></animate>')
            for outfit, flag in (('personal', 'isPersonal'), ('work', 'isWork')):
                out.append(f'<g display="{{{{{flag}}}}}">')
                out.append(paths(frame(mood, outfit, n)))
                out.append('</g>')
            out.append('</g>')
        out.append('</g>')
    out.append('</g>')
    return '\n'.join(out)


def png(path):
    from PIL import Image, ImageDraw
    cell, pad = 8, 10
    moods = ['idle', 'working', 'needs', 'done', 'rest']
    cols = [(m, n) for m in moods for n in (0, 1)]
    im = Image.new('RGB', (len(cols) * (W * cell + pad) + pad, 2 * (H * cell + pad) + pad), (43, 43, 52))
    d = ImageDraw.Draw(im)
    for row, outfit in enumerate(('personal', 'work')):
        for col, (mood, n) in enumerate(cols):
            layers = frame(mood, outfit, n)
            ox, oy = pad + col * (W * cell + pad), pad + row * (H * cell + pad)
            for k, pts in layers.items():
                colour = TRIM_PREVIEW if k == TRIM else k
                rgb = tuple(int(colour[i:i + 2], 16) for i in (1, 3, 5))
                for (x, y) in pts:
                    d.rectangle([ox + x * cell, oy + y * cell, ox + x * cell + cell - 1, oy + y * cell + cell - 1], fill=rgb)
    im.save(path)


if __name__ == '__main__':
    if sys.argv[1:2] == ['--png']:
        png(sys.argv[2])
    else:
        print(block())
