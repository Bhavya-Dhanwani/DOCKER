"""Cuts the filmed shots together: grade, glow, grain, captions, sound. Writes public/media.

    python cut.py            (after film.sh; needs numpy and ffmpeg)
"""
import os
import subprocess
import sys
import wave

import numpy as np

HERE = os.path.dirname(os.path.abspath(__file__))
os.chdir(HERE)
OUT = '../public/media'
FPS, RATE = 24, 48000
# shot, from, to (seconds), what the caption says
CUT = [
    ('heavy', 0.2, 3.8, 'Docker Desktop, installed.'),
    ('breach', 0.2, 4.0, 'Sasta Docker, installed.'),
    ('images', 0.4, 3.6, 'It runs your images.'),
    ('containers', 0.5, 4.0, 'Your containers.'),
    ('builds', 0.0, 3.7, 'Your builds.'),
    ('compose', 0.4, 3.6, 'Your compose files.'),
    ('networks', 0.4, 3.6, 'Your networks.'),
    ('kubernetes', 0.3, 3.8, 'Even Kubernetes.'),
    ('api', 0.6, 4.0, "Docker's own CLI can talk to it."),
    ('end', 0.0, 4.0, 'Free. For Windows, macOS and Linux.'),
]
CLIPS = ['containers', 'builds', 'compose', 'networks', 'kubernetes', 'images', 'api']

# glow round what is bright, a little more contrast, darker corners, grain
LOOK = (
    'eq=contrast=1.06:saturation=1.12,format=gbrp,split[a][b];[b]curves=all=0/0 0.62/0 1/0.85,gblur=sigma=16,format=gbrp[c];[a][c]blend=all_mode=screen,'
    'vignette=PI/5.5,noise=alls=7:allf=t,format=yuv420p'
)
X264 = '-c:v libx264 -preset slow -pix_fmt yuv420p -movflags +faststart'.split()


def ffmpeg(*args):
    subprocess.run(['ffmpeg', '-y', '-v', 'error', *map(str, args)], check=True)


# ---------------------------------------------------------------- sound
rng = np.random.default_rng(7)
length = sum(b - a for _, a, b, _ in CUT)
mix = np.zeros((int((length + 0.1) * RATE), 2))


def low(x, hz):
    """Everything above hz goes, gently."""
    f = np.fft.rfftfreq(len(x), 1 / RATE)
    return np.fft.irfft(np.fft.rfft(x) / np.sqrt(1 + (f / hz) ** 4), len(x))


def add(sound, at, gain=1.0, pan=0.0):
    i = int(at * RATE)
    if i < 0:
        sound, i = sound[-i:], 0
    sound = sound[: len(mix) - i]
    mix[i:i + len(sound), 0] += sound * gain * (1 - max(0, pan))
    mix[i:i + len(sound), 1] += sound * gain * (1 + min(0, pan))


secs = lambda s: np.arange(int(s * RATE)) / RATE
hiss = lambda s: rng.standard_normal(int(s * RATE))
fade = lambda x, a, b: x * np.minimum(1, np.arange(len(x)) / (a * RATE)) * np.minimum(1, np.arange(len(x))[::-1] / (b * RATE))


def boom(hz=46, s=1.6):
    t = secs(s)
    return np.sin(2 * np.pi * (hz * t + 26 * (1 - np.exp(-t * 22)) / 22 * 3)) * np.exp(-t * 3.2) + 0.5 * low(hiss(s), 320) * np.exp(-t * 14)


def clang(hz=210, s=1.3):
    t = secs(s)
    return sum(np.sin(2 * np.pi * hz * r * t + r) * np.exp(-t * (4 + r * 1.6)) / (1 + r * 0.4) for r in (1, 1.58, 2.31, 3.42, 4.9)) * 0.4


def splash(s=1.8):
    t = secs(s)
    x = hiss(s)
    return (low(x, 5200) - low(x, 380)) * np.minimum(1, t * 14) * np.exp(-t * 2.4)


def horn(hz, s):
    t = secs(s)
    return fade(np.tanh(2.2 * sum(np.sin(2 * np.pi * hz * k * t + 0.3 * np.sin(t * 5)) / k for k in (1, 2, 3, 4))), 0.25, 0.7) * 0.4


def tone(hz, s, decay=0.0, bright=3):
    t = secs(s)
    return sum(np.sin(2 * np.pi * hz * k * t) / k ** 1.8 for k in range(1, bright + 1)) * np.exp(-t * decay)


starts = {}
at = 0.0
for name, a, b, _ in CUT:
    starts[name] = at - a  # when the shot's own zero falls
    at += b - a
on = lambda name, t: starts[name] + t

sea = low(hiss(len(mix) / RATE), 420)[: len(mix)]
t = np.arange(len(mix)) / RATE
add(sea * (0.65 + 0.35 * np.sin(t * 1.1) * np.sin(t * 0.37 + 1)), 0, 0.5)
wet = hiss(3.6)
add(fade(wet - low(wet, 1800), 0.1, 0.4), 0, 0.055)
for name in ('images', 'containers', 'compose'):
    x = hiss(3.6)
    add(fade(x - low(x, 2400), 0.05, 0.1), on(name, 0.4), 0.03)
add(horn(58, 2.9), 0.25, 0.5)
add(horn(43.6, 2.2), 1.1, 0.35)
add(splash(2.2), on('breach', 0.3), 0.55)
add(boom(40, 2), on('breach', 0.35), 0.8)
add(splash(2.0), on('breach', 2.72), 0.8, -0.3)
add(boom(36, 1.4), on('breach', 2.75), 0.9)
x = hiss(3.2)
add(fade(low(x, 900) - low(x, 140), 1.6, 0.5), on('images', 0.4), 0.9)
add(clang(150), on('containers', 2.12), 0.55)
add(boom(52), on('containers', 2.1), 0.9)
for i in range(8):
    add(boom(50 + i * 2, 0.7), on('builds', 0.35 + i * 0.4), 0.75)
    add(clang(260 + i * 34, 0.6), on('builds', 0.35 + i * 0.4), 0.28, (-1) ** i * 0.3)
for i in range(3):
    s = on('compose', 0.7 + i * 0.6)
    for d in (0, 0.12, 0.24):
        add(tone(2100, 0.03, 90), s + d, 0.25, i * 0.5 - 0.5)
    add(fade(tone(110 * (1, 1.25, 1.5)[i], max(0.3, on('compose', 3.6) - s), 0, 7), 0.03, 0.1), s + 0.24, 0.12, i * 0.5 - 0.5)
for i in range(13):
    add(tone(880 * (1, 1.2, 1.5, 1.8, 2)[i * 3 % 5], 0.7, 7, 2), on('networks', 0.45 + i * 0.24), 0.1, ((i * 5) % 7) / 3.5 - 1)
add(horn(87.3, 1.6), on('kubernetes', 0.5), 0.3, -0.4)
add(horn(65.4, 1.8), on('kubernetes', 1.4), 0.3, 0.4)
add(splash(1.6), on('api', 0.9), 0.35)
add(fade(tone(1318, 1.7, 1.6, 2), 0.35, 0.5), on('api', 2.1), 0.2)
# the tune: a pulse that starts when the whale jumps, over four chords
beat = 60 / 104
roots = [(43.65, 'm'), (34.65, 'M'), (51.91, 'M'), (38.89, 'M')]
s, i = on('breach', 0.35), 0
stop = on('end', 0.55)
while s < stop:
    hz, kind = roots[(i // 8) % 4]
    add(fade(np.tanh(2.6 * tone(hz, beat * 0.48, 5, 6)), 0.004, 0.02), s, 0.34)
    if i % 2 == 0:
        add(boom(48, 0.35), s, 0.42)
    else:
        x = hiss(0.09)
        add((x - low(x, 5000)) * np.exp(-secs(0.09) * 60), s, 0.11, 0.2)
    if i % 8 == 0:
        for k, r in enumerate((4, 4.757 if kind == 'm' else 5.04, 5.993, 8)):
            add(fade(tone(hz * r, beat * 4.4, 0.25, 4), 0.35, 0.8), s, 0.05, (-0.6, 0.6, -0.2, 0.2)[k])
    s += beat / 2
    i += 1
for k, r in enumerate((1, 2, 3, 4, 5.04, 6, 8)):  # and the last one, held
    add(fade(tone(43.65 * r * 1.0595, 3.9, 0.55, 4), 0.02, 1.2), on('end', 0.6), 0.16 / (1 + k * 0.25), (k % 3 - 1) * 0.5)
add(boom(40, 2), on('end', 0.6), 0.8)
for i in range(14):  # the glasses come down in steps
    add(tone(520 - i * 14, 0.05, 50), on('end', 0.6 + i * 1.5 / 14), 0.1)
add(clang(330, 1.0), on('end', 2.1), 0.35)

mix = np.tanh(mix / np.abs(mix).max() * 1.9) * 0.86
mix[-int(0.5 * RATE):] *= np.linspace(1, 0, int(0.5 * RATE))[:, None]
with wave.open('renders/sound.wav', 'wb') as w:
    w.setnchannels(2), w.setsampwidth(2), w.setframerate(RATE)
    w.writeframes((mix * 32767).astype('<i2').tobytes())
if sys.argv[1:] == ['sound']:
    sys.exit()

# ---------------------------------------------------------------- picture
put = lambda text: text.replace("'", '\u2019').replace(':', '\\:').replace(',', '\\,')
font = '../src/fonts/PPFormula-NarrowSemibold.ttf'
args, chains = [], []
for i, (name, a, b, say) in enumerate(CUT):
    args += ['-framerate', FPS, '-start_number', round(a * FPS) + 1, '-t', b - a, '-i', f'renders/{name}/%04d.jpg']
    n = b - a
    alpha = f"alpha='min(1,max(0,(t-0.25)*5))*min(1,max(0,({n:.2f}-t-0.1)*8))'" if name != 'end' else "alpha='min(1,max(0,(t-2.3)*4))'"
    text = f"drawtext=fontfile={font}:text='{put(say)}':fontsize=h/19:fontcolor=0xf1f1ee:x=h/22:y=h-h/22-th:{alpha}"
    if name == 'end':
        text += f",drawtext=fontfile={font}:text='github.com/Bhavya-Dhanwani/DOCKER':fontsize=h/26:fontcolor=0xd4ff3f:x=w-tw-h/22:y=h-h/22-th:{alpha}"
    chains.append(f'[{i}]{LOOK.replace("[a]", f"[a{i}]").replace("[b]", f"[b{i}]").replace("[c]", f"[c{i}]")},{text},setsar=1[v{i}]')
join = ''.join(f'[v{i}]' for i in range(len(CUT)))
ffmpeg(*args, '-i', 'renders/sound.wav', '-filter_complex', ';'.join(chains) + f';{join}concat=n={len(CUT)}[v]',
       '-map', '[v]', '-map', f'{len(CUT)}:a', *X264, '-crf', 28, '-c:a', 'aac', '-b:a', '128k', '-shortest', f'{OUT}/film.mp4')
ffmpeg('-sseof', '-0.6', '-i', f'{OUT}/film.mp4', '-frames:v', 1, f'{OUT}/film.webp')
ffmpeg('-i', 'renders/end/0092.jpg', '-vf', LOOK.replace('format=yuv420p', 'scale=1200:675,crop=1200:630'), '-frames:v', 1, '-q:v', 3, f'{OUT}/share.jpg')

# the clips loop: the last half second melts into the first
for name in CLIPS:
    n = 4.0 if name not in ('images',) else 3.9
    ffmpeg('-framerate', FPS, '-i', f'renders/{name}/%04d.jpg', '-filter_complex',
           f'[0]{LOOK},split[x][y];[x]trim=0.5:{n},setpts=PTS-STARTPTS[m];[y]trim=0:0.5,setpts=PTS-STARTPTS[s];[m][s]xfade=duration=0.45:offset={n - 0.5 - 0.46:.2f}',
           '-an', *X264, '-crf', 26, f'{OUT}/{name}.mp4')
    ffmpeg('-ss', 1.6, '-i', f'{OUT}/{name}.mp4', '-frames:v', 1, f'{OUT}/{name}.webp')
