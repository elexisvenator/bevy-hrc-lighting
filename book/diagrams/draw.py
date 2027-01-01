"""Draws the guide's diagrams: python book/diagrams/draw.py

Their rays and probes are where the lighting has them: at level n a probe's rays
end at (2^n, 2k - 2^n) cells from it. Colours come from book/theme/guide.css.
"""
from math import atan2, cos, pi, sin
from pathlib import Path

HERE = Path(__file__).parent


class Drawing:
    def __init__(self, name, wide, high, says):
        self.name = name
        self.parts = [
            f'<svg class="diagram" viewBox="0 0 {wide} {high}" role="img" aria-label="{says}">'
        ]

    def line(self, a, b, style="plain"):
        self.parts.append(
            f'<line class="{style}" x1="{a[0]:.1f}" y1="{a[1]:.1f}" x2="{b[0]:.1f}" y2="{b[1]:.1f}"/>'
        )

    def arrow(self, a, b, style="plain"):
        self.line(a, b, style)
        way = atan2(b[1] - a[1], b[0] - a[0])
        for side in (2.6, -2.6):
            self.line(b, (b[0] + 8 * cos(way + side), b[1] + 8 * sin(way + side)), style.replace("dash", ""))

    def dot(self, at, radius=3.5, style="dot"):
        self.parts.append(f'<circle class="{style}" cx="{at[0]:.1f}" cy="{at[1]:.1f}" r="{radius}"/>')

    def rect(self, x, y, w, h, style="box", round_by=0):
        self.parts.append(
            f'<rect class="{style}" x="{x:.1f}" y="{y:.1f}" width="{w:.1f}" height="{h:.1f}" rx="{round_by}"/>'
        )

    def area(self, points, style):
        points = " ".join(f"{x:.1f},{y:.1f}" for x, y in points)
        self.parts.append(f'<polygon class="{style}" points="{points}"/>')

    def text(self, at, says, style="", anchor="middle"):
        self.parts.append(
            f'<text class="{style}" x="{at[0]:.1f}" y="{at[1]:.1f}" text-anchor="{anchor}">{says}</text>'
        )

    def save(self):
        (HERE / f"{self.name}.svg").write_text("\n".join([*self.parts, "</svg>"]) + "\n", "utf8")


def ray(n, k):
    """Where ray k of a level n probe ends, in cells from it."""
    return 2**n, 2 * k - 2**n


def fluence():
    d = Drawing("fluence", 720, 270, "A point on the floor gathers light along rays in every direction")
    eye = (330, 140)
    lamp, glass, wall = (90, 70), (480, 200), (560, 40)
    d.rect(glass[0], glass[1] - 75, 14, 120, "cool-area")
    d.rect(wall[0], wall[1] - 30, 30, 100, "wall")
    d.dot(lamp, 24, "warm-fill")
    d.dot((650, 210), 18, "warm-fill")
    for i in range(24):
        way = 2 * pi * i / 24 + 0.02
        d.line(eye, (eye[0] + 62 * cos(way), eye[1] + 62 * sin(way)), "rule")
    d.line(eye, lamp, "warm")
    d.line(eye, (650, 210), "cool")
    d.line(eye, (wall[0], 72), "plain")
    d.dot(eye, 5)
    d.text((lamp[0], lamp[1] + 44), "a lamp: bright")
    d.text((glass[0] + 7, 265), "glass: dims and tints")
    d.text((650, 250), "another lamp")
    d.text((wall[0] + 15, 128), "a wall: dark")
    d.text((eye[0], 226), "the point being lit", "strong")
    d.save()


def penumbra():
    d = Drawing("penumbra", 720, 300, "The edge of a shadow is sharp near the wall and soft far from it")
    top, bottom, edge = (70, 60), (70, 150), (250, 130)
    d.rect(58, 60, 12, 90, "warm-fill")
    far = 655

    def past(a):
        slope = (edge[1] - a[1]) / (edge[0] - a[0])
        return far, edge[1] + slope * (far - edge[0])

    lit, dark = past(bottom), past(top)
    d.area([edge, lit, (far, 290), (238, 290), (238, 130)], "faint")
    d.area([edge, lit, dark], "warm-area")
    d.rect(238, 130, 12, 160, "wall")
    d.line(top, dark, "warm")
    d.line(bottom, lit, "warm")
    d.text((64, 46), "lamp")
    d.text((244, 120), "wall")
    for x, says in [(300, "near: sharp"), (600, "far: soft")]:
        y = [edge[1] + (p[1] - edge[1]) * (x - edge[0]) / (far - edge[0]) for p in (lit, dark)]
        d.line((x, y[0]), (x, y[1]), "cool")
        d.text((x, y[0] - 10), says, "strong")
    d.text((470, 272), "in shadow")
    d.text((470, 60), "fully lit")
    d.text((628, 200), "partly", "small")
    d.save()


def probes():
    d = Drawing("probes", 720, 430, "Probes of three levels: ordinary radiance cascades thin them both ways, holographic ones only along the light's path")
    cell, side = 20, 8
    for row, (says, both) in enumerate([("Ordinary", True), ("Holographic", False)]):
        top = 40 + row * 205
        d.text((52, top + 76), says, "strong")
        d.text((52, top + 93), "radiance cascades", "small")
        for n in range(3):
            left = 130 + n * 200
            if row == 0:
                d.text((left + side * cell / 2, 22), f"Level {n}", "strong")
            d.rect(left, top, side * cell, side * cell, "box")
            step = 2**n
            for x in range(0, side, step):
                for y in range(0, side, step if both else 1):
                    at = (left + (x + 0.5) * cell, top + (y + 0.5) * cell)
                    if both:
                        at = (left + (x + step / 2) * cell, top + (y + step / 2) * cell)
                        for i in range(4 * 4**n if n < 2 else 32):
                            way = 2 * pi * (i + 0.5) / (4 * 4**n if n < 2 else 32)
                            reach = 0.42 * step * cell
                            d.line(at, (at[0] + reach * cos(way), at[1] + reach * sin(way)), "rule")
                    d.dot(at, 2.6, "cool-fill")
            if not both:
                y = 3
                at = (left + 0.5 * cell, top + (y + 0.5) * cell)
                for k in range(2**n + 1):
                    dx, dy = ray(n, k)
                    # As far as the edge of the box.
                    fits = min(1, (y + 0.5) / max(-dy, 0.1)) * cell
                    d.line(at, (at[0] + dx * fits, at[1] + dy * fits), "warm")
    d.save()


def quadrants():
    d = Drawing("quadrants", 720, 250, "The directions round a cell split into four quarters, each worked out by itself")
    middle, far = (150, 125), 100
    for i, (style, says, at) in enumerate([
        ("warm-area", "right", (70, 5)), ("cool-area", "up", (0, -66)),
        ("warm-area", "left", (-70, 5)), ("cool-area", "down", (0, 76)),
    ]):
        a, b = pi / 4 - i * pi / 2, -pi / 4 - i * pi / 2
        reach = far * 2**0.5
        points = [middle] + [(middle[0] + reach * cos(w), middle[1] + reach * sin(w)) for w in (a, b)]
        d.area(points, style)
        d.text((middle[0] + at[0], middle[1] + at[1]), says)
    d.dot(middle, 5)
    d.arrow((275, 125), (345, 125))
    for i, style in enumerate(["warm-area", "cool-area", "warm-area", "cool-area"]):
        x, y = 375 + (i % 2) * 180, 20 + (i // 2) * 115
        d.rect(x, y, 90, 90, "box")
        for r in range(6):
            for c in range(0, 6, 2):
                d.dot((x + 12 + c * 13, y + 12 + r * 13), 2, "dot")
        d.area([(x + 12, y + 51), (x + 78, y + 84), (x + 78, y + 18)], style)
        d.text((x + 98, y + 50), ["as it is", "turned 90°", "turned 180°", "turned 270°"][i], "small", "start")
    d.save()


def rays():
    d = Drawing("rays", 720, 330, "The rays of a probe at levels 0 to 3: twice as many each level, and twice as long")
    cell, left = 17, 26
    for n in range(4):
        d.text((left + 2**n * cell / 2, 320), f"Level {n}", "strong")
        at = (left, 160)
        d.line((left + 2**n * cell, 160 - 2**n * cell), (left + 2**n * cell, 160 + 2**n * cell), "rule")
        for k in range(2**n + 1):
            dx, dy = ray(n, k)
            end = (at[0] + dx * cell, at[1] + dy * cell)
            d.line(at, end, "cool")
            d.dot(end, 3, "dot")
        d.dot(at, 4.5, "cool-fill")
        left += 2**n * cell + 70
    d.text((660, 90), "ends are always", "small")
    d.text((660, 106), "2 cells apart", "small")
    d.save()


def extend():
    d = Drawing("extend", 720, 300, "Long rays are joined from two short ones: straight where that fits, else the average of two bent ones")
    cell = 22
    for left, k, says in [(50, 6, "Even rays: one straight join"), (420, 5, "Odd rays: the average of two bent ones")]:
        n = 2
        at = (left, 190)
        for c in range(0, 9, 4):
            d.line((left + c * cell, 50), (left + c * cell, 262), "rule")
        whole = ray(n + 1, k)
        pairs = [(k // 2, k // 2)] if k % 2 == 0 else [(k // 2, k // 2 + 1), (k // 2 + 1, k // 2)]
        for (first, then), style in zip(pairs, ("warm", "cool")):
            a = ray(n, first)
            b = ray(n, then)
            mid = (at[0] + a[0] * cell, at[1] - a[1] * cell)
            end = (mid[0] + b[0] * cell, mid[1] - b[1] * cell)
            d.line(at, mid, style)
            d.line(mid, end, style)
            d.dot(mid, 4, style + "-fill")
        end = (at[0] + whole[0] * cell, at[1] - whole[1] * cell)
        if k % 2:
            d.line(at, end, "plain dash")
        d.dot(at, 5)
        d.dot(end, 4)
        d.text((left + 4 * cell, 30), says, "strong")
        d.text((left, 282), "the probe", "small")
        d.text((left + 4 * cell, 282), "4 cells along", "small")
        d.text((left + 8 * cell, 282), "8 cells", "small")
    d.save()


def merge():
    d = Drawing("merge", 720, 330, "A cone is split in two, and each half is carried on by a probe of the next level")
    cell = 26
    for left, odd, says in [(40, True, "No probe of the next level here"), (390, False, "One here already")]:
        at = (left + 20, 215)
        n = 1
        d.text((left + 145, 16), says, "strong")
        for c in range(0, 9, 2):
            above = (c % 4 == 2) == odd
            for r in range(-6, 5):
                spot = (at[0] + c * cell, at[1] + r * cell)
                if 40 < spot[1] < 300:
                    d.dot(spot, 3 if above else 1.6, "dot" if above else "faint")
        top, low = ray(n, 2), ray(n, 1)
        reach = 1 if odd else 2
        for (dx, dy), style in ((top, "warm"), (low, "cool")):
            end = (at[0] + reach * dx * cell, at[1] - reach * dy * cell)
            # The half of the cone that goes with this edge.
            a, b = (ray(n + 1, 3), ray(n + 1, 4)) if style == "warm" else (ray(n + 1, 2), ray(n + 1, 3))
            far = 1.15 if odd else 0.82
            d.area([end] + [(end[0] + far * x * cell, end[1] - far * y * cell) for x, y in (a, b)], f"{style}-area")
            if not odd:
                d.area([at] + [(at[0] + 0.95 * x * cell, at[1] - 0.95 * y * cell) for x, y in (a, b)], f"{style}-area")
            d.line(at, end, style)
            d.dot(end, 4.5, f"{style}-fill")
        d.dot(at, 5.5)
    d.text((185, 322), "trace to the next column, and carry on from there", "small")
    d.text((535, 322), "average its own cones with ones twice as far", "small")
    d.save()


def pipeline():
    d = Drawing("pipeline", 720, 300, "The steps of a frame, from drawing the scene into the grid to the picture on the screen")
    steps = [
        ("Paint", "shapes and canvases", "into the grid"),
        ("Prepare", "add last frame's", "bounced light"),
        ("Trace", "the shortest rays,", "levels 0 to 2"),
        ("Extend", "join them into", "longer ones"),
        ("Merge", "cones, from the", "longest down"),
        ("Gather", "four quadrants,", "and a small blur"),
        ("Apply", "light × colour,", "maps, shadows"),
    ]
    spots = [(20, 30), (200, 30), (380, 30), (560, 30), (560, 180), (380, 180), (200, 180)]
    for (x, y), (name, a, b) in zip(spots, steps):
        d.rect(x, y, 140, 84, "box", 6)
        d.text((x + 70, y + 26), name, "strong")
        d.text((x + 70, y + 48), a, "small")
        d.text((x + 70, y + 64), b, "small")
    for i in range(3):
        d.arrow((spots[i][0] + 140, 72), (spots[i + 1][0], 72))
    d.arrow((630, 114), (630, 180))
    for i in (4, 5):
        d.arrow((spots[i][0], 222), (spots[i + 1][0] + 140, 222))
    d.arrow((200, 222), (90, 222))
    d.text((60, 226), "screen", "strong")
    # Bounce light goes round again.
    d.line((450, 180), (450, 148), "warm dash")
    d.line((450, 148), (270, 148), "warm dash")
    d.arrow((270, 148), (270, 114), "warm")
    d.text((360, 166), "next frame, for bounce light", "small")
    d.save()


for draw in (fluence, penumbra, probes, quadrants, rays, extend, merge, pipeline):
    draw()
