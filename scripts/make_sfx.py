"""Generates Pebble's sound effects: short, soft, glassy tones on one pentatonic scale.

Run: python scripts/make_sfx.py   (writes src/crates/teko-win/assets/sfx/*.wav; deterministic)
The names must match teko_core::sfx::Sfx::name. Everything is synthesised here, so the sounds
belong to the project: no samples, no licences.
"""
import math
import pathlib
import random
import struct
import wave

RATE = 44100
OUT = pathlib.Path(__file__).resolve().parents[1] / "src" / "crates" / "teko-win" / "assets" / "sfx"

# C major pentatonic, in Hz.
C4, G4, A4 = 261.63, 392.00, 440.00
C5, D5, E5, G5, A5 = 523.25, 587.33, 659.25, 783.99, 880.00
C6, E6, G6 = 1046.50, 1318.51, 1567.98


def mix(*parts, length=None):
    n = max(len(p[1]) + p[0] for p in parts) if length is None else length
    out = [0.0] * n
    for start, samples in parts:
        for i, v in enumerate(samples):
            if start + i < n:
                out[start + i] += v
    return out


def bell(freq, dur, gain=1.0, decay=0.09, glide=None):
    """A soft struck tone: a sine with a quiet octave and a glassy inharmonic partial."""
    n = int(RATE * dur)
    out = []
    phase = 0.0
    for i in range(n):
        t = i / RATE
        f = freq if glide is None else freq + (glide - freq) * min(1.0, t / dur)
        phase += 2 * math.pi * f / RATE
        env = math.exp(-t / decay) * min(1.0, t / 0.004)
        v = math.sin(phase) + 0.25 * math.sin(2 * phase) + 0.08 * math.sin(2.76 * phase)
        out.append(v * env * gain)
    return out


def soft(freq, dur, gain=1.0, glide=None):
    """A smooth tone with a rounded envelope (no strike), for rising and falling pairs."""
    n = int(RATE * dur)
    out = []
    phase = 0.0
    for i in range(n):
        t = i / RATE
        f = freq if glide is None else freq + (glide - freq) * (t / dur)
        phase += 2 * math.pi * f / RATE
        env = math.sin(math.pi * min(1.0, t / dur)) ** 2
        out.append((math.sin(phase) + 0.18 * math.sin(2 * phase)) * env * gain)
    return out


def noise(dur, gain, lo, hi, seed):
    """Band-limited noise whose band slides from `lo` to `hi` Hz: a whoosh."""
    rnd = random.Random(seed)
    n = int(RATE * dur)
    out = []
    low = 0.0
    for i in range(n):
        t = i / n
        cutoff = lo + (hi - lo) * t
        a = min(1.0, 2 * math.pi * cutoff / RATE)
        low += a * (rnd.uniform(-1, 1) - low)
        env = math.sin(math.pi * t) ** 1.5
        out.append(low * env * gain * 3.0)
    return out


def click(dur, gain, seed, bright=0.6):
    rnd = random.Random(seed)
    n = int(RATE * dur)
    prev = 0.0
    out = []
    for i in range(n):
        x = rnd.uniform(-1, 1)
        hp = x - prev * bright  # leans to the high side: a crisp tick
        prev = x
        out.append(hp * math.exp(-i / (RATE * dur / 5)) * gain)
    return out


def at(ms, samples):
    return (int(RATE * ms / 1000), samples)


SOUNDS = {
    # the shortcut: Pebble wakes and flies in
    "fly": lambda: mix(at(0, noise(0.30, 0.22, 500, 3200, 1)), at(0, soft(C4, 0.30, 0.16, glide=C5))),
    # the menu blooms open
    "bloom": lambda: mix(at(0, bell(C5, 0.30, 0.30, 0.10)), at(55, bell(E5, 0.30, 0.28, 0.10)), at(110, bell(G5, 0.34, 0.26, 0.12))),
    # moving between choices
    "tick": lambda: bell(E6, 0.06, 0.34, 0.012),
    # a choice is picked
    "pick": lambda: mix(at(0, bell(G5, 0.18, 0.5, 0.06)), at(0, bell(G5 * 2, 0.08, 0.12, 0.03))),
    # the answer arrives
    "answer": lambda: mix(at(0, bell(G5, 0.50, 0.30, 0.16)), at(110, bell(C6, 0.45, 0.34, 0.16))),
    # the answer replaced the text
    "replace": lambda: mix(at(0, bell(C5, 0.22, 0.36, 0.08)), at(95, bell(G5, 0.30, 0.40, 0.12))),
    # the answer was copied
    "copy": lambda: mix(at(0, bell(A5, 0.09, 0.30, 0.025)), at(0, click(0.012, 0.20, 3))),
    # something went wrong, gently
    "oops": lambda: mix(at(0, soft(A4, 0.17, 0.34)), at(120, soft(E5 / 2 * 1.0, 0.24, 0.34))),
    # closed or dismissed: Pebble goes home
    "fold": lambda: mix(at(0, soft(G5, 0.14, 0.26, glide=C5)), at(0, noise(0.16, 0.08, 2600, 600, 5))),
    # push-to-talk starts and stops
    "rec_on": lambda: mix(at(0, bell(E5, 0.10, 0.30, 0.04)), at(70, bell(A5, 0.14, 0.34, 0.06))),
    "rec_off": lambda: mix(at(0, bell(A5, 0.10, 0.30, 0.04)), at(70, bell(E5, 0.14, 0.32, 0.06))),
    # reading aloud starts and stops
    "speak_on": lambda: soft(D5, 0.20, 0.34, glide=G5),
    "speak_off": lambda: soft(G5, 0.20, 0.30, glide=D5),
    # a screen area is captured
    "shutter": lambda: mix(at(0, click(0.020, 0.55, 7, 0.8)), at(55, click(0.040, 0.40, 8, 0.7))),
    # chat: message sent, reply finished
    "send": lambda: soft(C5, 0.15, 0.32, glide=G5),
    "receive": lambda: mix(at(0, bell(G5, 0.18, 0.30, 0.07)), at(100, bell(C6, 0.30, 0.32, 0.12))),
    # voice command
    "listen_start": lambda: mix(at(0, bell(E5, 0.14, 0.30, 0.05)), at(70, bell(A5, 0.16, 0.34, 0.06)), at(140, bell(E6, 0.14, 0.22, 0.05))),
    "plan_ready": lambda: mix(at(0, bell(G5, 0.12, 0.30, 0.05)), at(70, bell(C6, 0.18, 0.34, 0.07))),
    "step_1": lambda: bell(C5, 0.22, 0.45, 0.09),
    "step_2": lambda: bell(D5, 0.22, 0.45, 0.09),
    "step_3": lambda: bell(E5, 0.22, 0.45, 0.09),
    "step_4": lambda: bell(G5, 0.22, 0.45, 0.09),
    "step_5": lambda: bell(A5, 0.22, 0.45, 0.09),
    "step_6": lambda: bell(C6, 0.24, 0.45, 0.10),
    "ask": lambda: mix(at(0, bell(G5, 0.16, 0.34, 0.07)), at(120, bell(E5, 0.28, 0.34, 0.12))),
    "all_done": lambda: mix(at(0, bell(C5, 0.16, 0.28, 0.06)), at(60, bell(E5, 0.16, 0.28, 0.06)), at(120, bell(G5, 0.18, 0.30, 0.07)), at(185, bell(C6, 0.38, 0.34, 0.14))),
    "refuse": lambda: mix(at(0, soft(329.63, 0.14, 0.34)), at(160, soft(329.63, 0.20, 0.34))),
    "undo": lambda: mix(at(0, soft(G5, 0.22, 0.34, glide=C5)), at(110, bell(C5, 0.14, 0.18, 0.05))),
    # Do it for me: Teko takes the pointer
    "take_on": lambda: mix(at(0, soft(C5, 0.18, 0.30, glide=A5)), at(80, bell(E6, 0.22, 0.28, 0.08))),
    # Comet: the pointer glides, a glass tick on each click
    "whoosh": lambda: noise(0.28, 0.20, 500, 2600, 11),
    "glass": lambda: mix(at(0, bell(E6, 0.10, 0.40, 0.03)), at(0, bell(G6, 0.06, 0.12, 0.015))),
    # Teko types (every few letters)
    "key": lambda: mix(at(5, click(0.014, 0.50, 13, 0.7)), at(0, bell(2637.0, 0.045, 0.30, 0.02))),
    # a risky button waits for the person
    "your_turn": lambda: mix(at(0, bell(E5, 0.14, 0.34, 0.06)), at(130, bell(A5, 0.20, 0.34, 0.08))),
    # Route: a light pencil stroke while the path draws (clicks climb step_1..step_6)
    "pencil": lambda: noise(0.22, 0.20, 3000, 4800, 17),
    # Halo: a small crisp click, nothing else
    "crisp": lambda: mix(at(5, click(0.012, 0.60, 19, 0.85)), at(0, bell(1250.0, 0.045, 0.25, 0.012))),
}

# Quieter than the rest: they repeat while Teko works.
PEAK = {"whoosh": 0.3, "key": 0.28, "pencil": 0.27, "crisp": 0.4}



def finish(samples, peak=0.5):
    top = max(abs(v) for v in samples) or 1.0
    k = peak / top
    fade = int(RATE * 0.004)
    out = [v * k for v in samples]
    for i in range(min(fade, len(out))):
        out[i] *= i / fade
        out[-1 - i] *= i / fade
    return out


def write(path, samples):
    with wave.open(str(path), "wb") as w:
        w.setnchannels(1)
        w.setsampwidth(2)
        w.setframerate(RATE)
        w.writeframes(b"".join(struct.pack("<h", int(max(-1, min(1, v)) * 32767)) for v in samples))


def main():
    OUT.mkdir(parents=True, exist_ok=True)
    for name, make in SOUNDS.items():
        samples = finish(make(), PEAK.get(name, 0.5))
        write(OUT / f"{name}.wav", samples)
        print(f"{name:10} {len(samples) / RATE * 1000:5.0f} ms")


if __name__ == "__main__":
    main()
