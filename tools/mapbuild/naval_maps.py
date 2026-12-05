#!/usr/bin/env python3
"""Asymmetric naval maps: sea power matters, but land still decides.

Usage: python3 tools/mapbuild/naval_maps.py [--out maps]

Writes four maps (deterministic; no dependencies beyond the standard library):
- mainland-islands: a large mainland and four smaller islands offshore.
- world-naval: two unequal continents (an "Americas" of two lobes joined by an isthmus, and a
  larger "Eurasia-Africa"), an ocean between them, and two offshore islands.
- inland-sea: a ring of land around an inner sea with an island in it; the land route goes
  around, and the sea is the shortcut.
- europe-naval: `europe-napoleonic` with sea zones, and the long sea lanes removed (Britain is
  no longer joined to the continent by land, so invading it takes ships). The shapes file is
  copied, so the viewer draws the real borders.

Generated maps are built on a 10 px grid: each landmass is a union of ellipses and boxes; its
territories are a restricted Voronoi partition of points scattered on it (cells that touch
are adjacent); regions grow from far-apart seeds; sea zones are a flood-fill partition of the
water from scattered seeds; a territory coasts every sea zone its cells touch. Region bonuses
follow `arena mapgen`, (size + 2 * exposed territories) / 3.5, where exposed means a land border
with another region or a coast, scaled by 0.75 (most territories here are coastal).
"""
import argparse
import json
import math
import os
import random
import shutil

STEP = 10

# ---------------------------------------------------------------------------------------------
# Names (same flavour as the Rust generator).
ONSETS = ["b", "br", "c", "d", "dr", "f", "g", "gr", "h", "k", "l", "m", "n", "p", "r", "s", "st", "t", "th", "v", "w", "z"]
VOWELS = ["a", "e", "i", "o", "u", "ae", "ia", "ou"]
CODAS = ["", "", "n", "r", "s", "l", "th", "nd", "rk", "m"]
SUFFIXES = ["", "", "", "ford", "mere", "holm", "vale", "wick", "moor", "gate"]


def syllable(rng):
    return rng.choice(ONSETS) + rng.choice(VOWELS) + rng.choice(CODAS)


def place_name(rng, used):
    while True:
        n = (syllable(rng) + (syllable(rng) if rng.random() < 0.5 else "") + rng.choice(SUFFIXES)).capitalize()
        if n not in used:
            used.add(n)
            return n


def region_name(rng, used):
    while True:
        n = (syllable(rng) + syllable(rng)).capitalize() + rng.choice(["ia", "land", "mark", "a"])
        if n not in used:
            used.add(n)
            return n


# ---------------------------------------------------------------------------------------------
# Shapes.
def ellipse(cx, cy, rx, ry):
    return lambda x, y: ((x - cx) / rx) ** 2 + ((y - cy) / ry) ** 2 <= 1.0


def box(x0, y0, x1, y1):
    return lambda x, y: x0 <= x <= x1 and y0 <= y <= y1


def build(spec, seed):
    """spec: id, name, width, height, landmasses [{name, shapes, minus, territories,
    regions, region_names?}], sea_spacing. Returns a map dict."""
    rng = random.Random(seed)
    W, H = spec["width"], spec["height"]
    gw, gh = int(W // STEP), int(H // STEP)
    cells = [(i, j) for j in range(gh) for i in range(gw)]
    centre = lambda c: (c[0] * STEP + STEP / 2, c[1] * STEP + STEP / 2)
    land = {}
    for li, lm in enumerate(spec["landmasses"]):
        for c in cells:
            x, y = centre(c)
            if c not in land and any(f(x, y) for f in lm["shapes"]) and not any(f(x, y) for f in lm.get("minus", [])):
                land[c] = li
    used = set()

    # Territory points per landmass: dart throwing, spacing relaxed until all fit.
    pts, pt_land = [], []
    for li, lm in enumerate(spec["landmasses"]):
        mine = [c for c in cells if land.get(c) == li]
        n = lm["territories"]
        d = math.sqrt(len(mine) * STEP * STEP / n) * 0.8
        while True:
            got, tries = [], 0
            while len(got) < n and tries < 20000:
                c = rng.choice(mine)
                p = centre(c)
                if all((p[0] - q[0]) ** 2 + (p[1] - q[1]) ** 2 >= d * d for q in got):
                    got.append(p)
                tries += 1
            if len(got) == n:
                break
            d *= 0.92
        pts += got
        pt_land += [li] * n
    nt = len(pts)

    # Restricted Voronoi: each land cell to the nearest point of its landmass.
    owner = {}
    for c, li in land.items():
        x, y = centre(c)
        owner[c] = min((t for t in range(nt) if pt_land[t] == li), key=lambda t: (pts[t][0] - x) ** 2 + (pts[t][1] - y) ** 2)
    adj = set()
    for (i, j), t in owner.items():
        for di, dj in ((1, 0), (0, 1)):
            u = owner.get((i + di, j + dj))
            if u is not None and u != t:
                if pt_land[u] != pt_land[t]:
                    raise SystemExit(f"{spec['id']}: landmasses {pt_land[t]} and {pt_land[u]} touch; move them apart")
                adj.add((min(t, u), max(t, u)))
    # Move each point to its cell's centroid (for drawing), keeping it on land.
    for t in range(nt):
        cs = [c for c, o in owner.items() if o == t]
        if not cs:
            raise SystemExit(f"{spec['id']}: territory {t} has no cells; change the seed")
        mx = sum(centre(c)[0] for c in cs) / len(cs)
        my = sum(centre(c)[1] for c in cs) / len(cs)
        best = min(cs, key=lambda c: (centre(c)[0] - mx) ** 2 + (centre(c)[1] - my) ** 2)
        pts[t] = (round(centre(best)[0]), round(centre(best)[1]))

    nbrs = [[] for _ in range(nt)]
    for a, b in adj:
        nbrs[a].append(b)
        nbrs[b].append(a)

    # Regions per landmass: far-apart seeds (graph distance), smallest region grows first.
    region = [-1] * nt
    regions = []
    for li, lm in enumerate(spec["landmasses"]):
        mine = [t for t in range(nt) if pt_land[t] == li]
        k = lm["regions"]
        seeds = [rng.choice(mine)]
        while len(seeds) < k:
            dist = bfs_dist(nbrs, seeds)
            seeds.append(max(mine, key=lambda t: (dist[t], rng.random())))
        base = len(regions)
        for r, sd in enumerate(seeds):
            region[sd] = base + r
            regions.append({"members": [sd]})
        left = len(mine) - k
        while left:
            order = sorted(range(base, base + k), key=lambda r: (len(regions[r]["members"]), rng.random()))
            for r in order:
                cand = sorted({m for t in regions[r]["members"] for m in nbrs[t] if region[m] == -1})
                if cand:
                    m = rng.choice(cand)
                    region[m] = r
                    regions[r]["members"].append(m)
                    left -= 1
                    break
            else:
                raise SystemExit("region growth stuck (landmass not connected?)")
        names = lm.get("region_names")
        for r in range(k):
            regions[base + r]["name"] = names[r] if names else region_name(rng, used)

    # Sea zones: seeds scattered on water, flood fill from all seeds at once.
    water = [c for c in cells if c not in land]
    sp = spec["sea_spacing"]
    seeds = []
    for _ in range(20000):
        c = rng.choice(water)
        p = centre(c)
        if all((p[0] - centre(q)[0]) ** 2 + (p[1] - centre(q)[1]) ** 2 >= sp * sp for q in seeds):
            seeds.append(c)
    zone = {c: z for z, c in enumerate(seeds)}
    frontier = list(seeds)
    while frontier:
        nxt = []
        rng.shuffle(frontier)
        for (i, j) in frontier:
            for di, dj in ((1, 0), (-1, 0), (0, 1), (0, -1)):
                c = (i + di, j + dj)
                if 0 <= c[0] < gw and 0 <= c[1] < gh and c not in land and c not in zone:
                    zone[c] = zone[(i, j)]
                    nxt.append(c)
        frontier = nxt
    coasts, sea_adj = set(), set()
    for (i, j), z in zone.items():
        for di in (-1, 0, 1):
            for dj in (-1, 0, 1):
                c = (i + di, j + dj)
                if c in owner:
                    coasts.add((owner[c], z))
                elif c in zone and zone[c] != z and (di == 0 or dj == 0):
                    a, b = sorted((z, zone[c]))
                    sea_adj.add((a, b))
    # Drop zones no territory coasts (open ocean far from land) unless they join others.
    coasted = {z for _, z in coasts}
    keep = [z for z in range(len(seeds)) if z in coasted]
    # Reconnect through dropped zones: a dropped zone joins all its kept neighbours pairwise.
    adjz = {z: set() for z in range(len(seeds))}
    for a, b in sea_adj:
        adjz[a].add(b)
        adjz[b].add(a)
    for z in range(len(seeds)):
        if z not in coasted:
            ks = sorted(adjz[z])
            for a in ks:
                for b in ks:
                    if a < b:
                        sea_adj.add((a, b))
                        adjz[a].add(b)
                        adjz[b].add(a)
    remap = {z: k for k, z in enumerate(keep)}
    sea_names = spec.get("sea_names", {})
    seas = []
    for z in keep:
        cs = [c for c, zz in zone.items() if zz == z]
        mx = sum(centre(c)[0] for c in cs) / len(cs)
        my = sum(centre(c)[1] for c in cs) / len(cs)
        best = min(cs, key=lambda c: (centre(c)[0] - mx) ** 2 + (centre(c)[1] - my) ** 2)
        seas.append({"id": remap[z], "name": place_name(rng, used) + " " + rng.choice(["Sea", "Sound", "Deep", "Bight", "Gulf"]), "x": round(centre(best)[0]), "y": round(centre(best)[1])})
    coasts = sorted((t, remap[z]) for t, z in coasts if z in remap)
    sea_adj = sorted({(remap[a], remap[b]) for a, b in sea_adj if a in remap and b in remap and a != b})

    # Bonuses.
    coastal = {t for t, _ in coasts}
    out_regions = []
    for r, reg in enumerate(regions):
        m = reg["members"]
        exposed = sum(1 for t in m if t in coastal or any(region[u] != r for u in nbrs[t]))
        bonus = max(1, round((len(m) + 2 * exposed) / 3.5 * spec.get("bonus_scale", 1.0)))
        out_regions.append({"id": r, "name": reg["name"], "bonus": bonus})
    terr = [{"id": t, "name": place_name(rng, used), "region": region[t], "x": pts[t][0], "y": pts[t][1]} for t in range(nt)]
    return {
        "id": spec["id"],
        "name": spec["name"],
        "width": W,
        "height": H,
        "regions": out_regions,
        "territories": terr,
        "adjacency": sorted([a, b] for a, b in adj),
        "seas": seas,
        "coasts": [list(c) for c in coasts],
        "sea_adjacency": [list(e) for e in sea_adj],
    }


def bfs_dist(nbrs, srcs):
    d = [10**9] * len(nbrs)
    q = list(srcs)
    for s in srcs:
        d[s] = 0
    for t in q:
        for u in nbrs[t]:
            if d[u] > d[t] + 1:
                d[u] = d[t] + 1
                q.append(u)
    return d


SPECS = [
    (
        {
            "id": "mainland-islands",
            "name": "Mainland and islands",
            "width": 1000,
            "height": 700,
            "bonus_scale": 0.75,
            "sea_spacing": 170,
            "landmasses": [
                {"shapes": [ellipse(420, 360, 330, 250), ellipse(250, 230, 150, 120), ellipse(560, 520, 180, 110)], "territories": 30, "regions": 5},
                {"shapes": [ellipse(870, 150, 75, 90)], "territories": 4, "regions": 1},
                {"shapes": [ellipse(880, 500, 70, 75)], "territories": 3, "regions": 1},
                {"shapes": [ellipse(105, 640, 75, 45)], "territories": 3, "regions": 1},
                {"shapes": [ellipse(560, 60, 90, 38)], "territories": 2, "regions": 1},
            ],
        },
        11,
    ),
    (
        {
            "id": "world-naval",
            "name": "Two worlds",
            "width": 1000,
            "height": 700,
            "bonus_scale": 0.75,
            "sea_spacing": 150,
            "landmasses": [
                # Americas: a northern and a southern lobe joined by an isthmus.
                {"shapes": [ellipse(170, 190, 130, 140), ellipse(230, 520, 85, 140), box(185, 300, 215, 400)], "territories": 14, "regions": 3},
                # Eurasia-Africa: one larger continent.
                {"shapes": [ellipse(700, 200, 260, 150), ellipse(620, 500, 110, 160), box(560, 300, 700, 380)], "territories": 26, "regions": 5},
                # Offshore islands: one off the big continent, one off the Americas.
                {"shapes": [ellipse(375, 110, 38, 50)], "territories": 2, "regions": 1},
                {"shapes": [ellipse(390, 420, 55, 32)], "territories": 2, "regions": 1},
            ],
        },
        5,
    ),
    (
        {
            "id": "inland-sea",
            "name": "Inland sea",
            "width": 1000,
            "height": 700,
            "bonus_scale": 0.75,
            "sea_spacing": 190,
            "landmasses": [
                {"shapes": [box(0, 0, 1000, 700)], "minus": [ellipse(500, 350, 300, 190)], "territories": 34, "regions": 6},
                {"shapes": [ellipse(560, 380, 70, 40)], "territories": 2, "regions": 1},
            ],
        },
        3,
    ),
]

# Europe: sea zones placed by hand on `europe-napoleonic` (coordinates in its 1000 x 1095 frame).
EUROPE_SEAS = [
    ("North Atlantic", 95, 420, ["Ireland", "Scotland"]),
    ("Irish Sea", 195, 505, ["Ireland", "Wales", "Northern England", "Scotland"]),
    ("English Channel", 230, 615, ["Southern England", "Brittany and Normandy", "Île-de-France and Picardy", "Brabant and Flanders"]),
    ("North Sea", 345, 455, ["Scotland", "Northern England", "Southern England", "Holland", "Brabant and Flanders", "Westphalia and Hanover", "Denmark", "Norway"]),
    ("Bay of Biscay", 160, 735, ["Brittany and Normandy", "Aquitaine", "León and Galicia"]),
    ("Iberian Atlantic", 30, 905, ["Portugal", "León and Galicia", "Andalusia", "Morocco"]),
    ("Western Mediterranean", 275, 930, ["Andalusia", "Morocco", "Aragon and Catalonia", "Languedoc", "Provence and Corsica", "Sardinia"]),
    ("Tyrrhenian Sea", 480, 885, ["Sardinia", "Provence and Corsica", "Piedmont", "Tuscany", "Papal States", "Naples", "Sicily"]),
    ("Adriatic Sea", 545, 800, ["Lombardy-Venetia", "Papal States", "Naples", "Illyria", "Albania and Epirus"]),
    ("Ionian Sea", 620, 960, ["Sicily", "Naples", "Albania and Epirus", "Greece"]),
    ("Aegean Sea", 765, 900, ["Greece", "Macedonia", "Rumelia", "Anatolia"]),
    ("Black Sea", 830, 735, ["Rumelia", "Moldavia", "Crimea and the Steppe", "Anatolia"]),
    ("Baltic Sea", 565, 405, ["Denmark", "Sweden", "Brandenburg", "Pomerania and Posen", "East Prussia", "Lithuania", "Livonia", "Finland", "Ingria"]),
]
EUROPE_SEA_ADJ = [
    ("North Atlantic", "Irish Sea"), ("North Atlantic", "North Sea"), ("North Atlantic", "English Channel"),
    ("North Atlantic", "Bay of Biscay"), ("North Atlantic", "Iberian Atlantic"), ("Irish Sea", "English Channel"),
    ("English Channel", "North Sea"), ("English Channel", "Bay of Biscay"), ("Bay of Biscay", "Iberian Atlantic"),
    ("Iberian Atlantic", "Western Mediterranean"), ("Western Mediterranean", "Tyrrhenian Sea"),
    ("Western Mediterranean", "Ionian Sea"), ("Tyrrhenian Sea", "Ionian Sea"), ("Adriatic Sea", "Ionian Sea"),
    ("Ionian Sea", "Aegean Sea"), ("Aegean Sea", "Black Sea"), ("North Sea", "Baltic Sea"),
]
# Land links over long water that ships now take over (short straits stay).
EUROPE_DROP = [
    ("Southern England", "Île-de-France and Picardy"), ("Southern England", "Brittany and Normandy"),
    ("Southern England", "Holland"), ("Ireland", "Wales"), ("Finland", "Livonia"), ("Brandenburg", "Sweden"),
    ("Naples", "Albania and Epirus"), ("Denmark", "Norway"), ("Illyria", "Papal States"), ("Piedmont", "Sardinia"),
]

# The 1805 scenario on europe-naval (docs/europe.md, section 1): seven major powers, then the
# minor powers (one seat each, run by the `minor` agent). Territory -> starting armies.
# Rookie marshals (rule `marshals.rookies`, rules round 3): the commanders who replace killed
# marshals, in order of appointment.
ROOKIES = {
    "France": [
        "Ney",
        "Murat",
        "Soult",
        "Lannes",
        "Bernadotte",
        "Augereau",
        "Suchet",
        "Marmont",
        "Victor",
        "Mortier",
        "Junot",
        "Bessières"
    ],
    "Britain": [
        "Beresford",
        "Hill",
        "Graham",
        "Picton",
        "Craufurd",
        "Paget",
        "Hope",
        "Abercromby"
    ],
    "Austria": [
        "Schwarzenberg",
        "Hiller",
        "Bellegarde",
        "Kienmayer",
        "Liechtenstein",
        "Radetzky",
        "Klenau",
        "Hohenzollern"
    ],
    "Prussia": [
        "Scharnhorst",
        "Gneisenau",
        "Yorck",
        "Bülow",
        "Kleist",
        "Rüchel",
        "Lestocq",
        "Tauentzien"
    ],
    "Russia": [
        "Barclay de Tolly",
        "Wittgenstein",
        "Buxhoeveden",
        "Tormasov",
        "Miloradovich",
        "Raevsky",
        "Dokhturov",
        "Platov"
    ],
    "Spain": [
        "La Romana",
        "Cuesta",
        "Ballesteros",
        "Reding",
        "O'Donnell",
        "Areizaga",
        "Freire",
        "Venegas"
    ],
    "Ottomans": [
        "Hurshid Pasha",
        "Hüsrev Pasha",
        "Celaleddin Pasha",
        "Pehlivan Pasha",
        "Derviş Pasha",
        "Ahmed Pasha",
        "Mehmed Ali",
        "Ibrahim Pasha"
    ],
}


# Difficulty labels (preset round 4; docs/europe.md, "Difficulty labels"): how hard each major is
# to win with against the agents, from its mean place score and outright win rate over the
# 7-greedy and mixed fields (runs/preset4 g-p4 and m-p4), with a one-line reason for a start screen.
DIFFICULTY = {
    "France": ("normal", "The strongest army and the best marshals, but every neighbour is an enemy and few cities fall to it for good."),
    "Britain": ("very_hard", "An island fortress with the strongest navy: almost never conquered, but with few cities in reach it almost never wins."),
    "Austria": ("easy", "A rich heartland with fortress lines, three marshals and coalition treaties that keep its flanks quiet early."),
    "Prussia": ("easy", "Compact and rich on the north German plain, neutral at first by treaty: the most frequent winner."),
    "Russia": ("normal", "Vast, far from danger and rich in men, but slow: its reform costs a whole turn's income."),
    "Spain": ("hard", "Far from the action and in decay: it must save 15 for a reform and rarely reaches enough cities to win."),
    "Ottomans": ("normal", "A sprawling empire with room to grow, held back by Janissary decay and restless Balkan provinces."),
}


def _nation(name, colour, territories, marshals=(), ships=(), **extra):
    d = {"name": name, "colour": colour, "territories": territories}
    if marshals:
        d["marshals"] = [{"name": n, "at": t, "army": a} for n, t, a in marshals]
    if name in ROOKIES:
        d["rookies"] = ROOKIES[name]
    if ships:
        d["ships"] = [{"kind": k, "sea": z, "count": c} if c > 1 else {"kind": k, "sea": z} for k, z, c in ships]
    d.update(extra)
    if name in DIFFICULTY:
        d["difficulty"], d["blurb"] = DIFFICULTY[name]
    return d


def _minor(name, colour, territories, goal=None):
    d = {"name": name, "colour": colour, "minor": True, "territories": territories}
    if goal:
        d["goal"] = goal
    return d


EUROPE_1805 = {
    "name": "Europe 1805",
    "minor_income_per": 2,
    "trade_zones": {"English Channel": 1, "North Sea": 1, "North Atlantic": 1, "Iberian Atlantic": 1},
    # Victory cities (docs/europe.md, section 3): territory -> city, 1 VP each.
    "victory_cities": {
        "Île-de-France and Picardy": "Paris", "Southern England": "London", "Austria": "Vienna",
        "Brandenburg": "Berlin", "Ingria": "St Petersburg", "Muscovy": "Moscow", "New Castile": "Madrid",
        "Portugal": "Lisbon", "Holland": "Amsterdam", "Lombardy-Venetia": "Milan", "Papal States": "Rome",
        "Naples": "Naples", "Warsaw": "Warsaw", "Bavaria": "Munich", "Denmark": "Copenhagen",
        "Rumelia": "Constantinople"},
    # Recruiting towns besides the victory cities (rule `scenario_rules.city_recruiting`:
    # units are placed only in cities; docs/europe.md, "Economy and recruitment").
    "cities": {
        "Champagne and Lorraine": "Strasbourg", "Brittany and Normandy": "Brest", "Provence and Corsica": "Toulon",
        "Northern England": "Liverpool", "Ireland": "Dublin",
        "Bohemia": "Prague", "Hungary": "Buda", "Illyria": "Trieste",
        "East Prussia": "Königsberg", "Silesia": "Breslau",
        "Lithuania": "Vilna", "Kyiv and Volhynia": "Kyiv", "Crimea and the Steppe": "Sevastopol",
        "Andalusia": "Seville", "Aragon and Catalonia": "Barcelona",
        "Anatolia": "Smyrna", "Serbia": "Belgrade", "Macedonia": "Salonica",
        "Sweden": "Stockholm", "Westphalia and Hanover": "Hanover", "Switzerland": "Bern",
        "Sardinia": "Cagliari"},
    # Province income (rule `scenario_rules.province_income`): base values paid to whoever
    # holds the province (unlisted: 0). With the home bonus (home provinces held / 2, rounded
    # up) an undamaged nation earns about its classic land income (docs/europe.md).
    "province_values": {
        "Île-de-France and Picardy": 2, "Holland": 1, "Lombardy-Venetia": 1,
        "Southern England": 2,
        "Austria": 2, "Bohemia": 1, "Hungary": 1,
        "Brandenburg": 2, "Silesia": 1, "Saxony": 1, "Warsaw": 1,
        "Ingria": 2, "Muscovy": 1, "Kyiv and Volhynia": 1,
        "New Castile": 1, "Portugal": 1,
        "Rumelia": 2, "Anatolia": 1, "Wallachia": 1,
        "Sweden": 1, "Denmark": 1, "Westphalia and Hanover": 1, "Bavaria": 1, "Switzerland": 1,
        "Papal States": 1, "Naples": 1, "Sardinia": 0},
    "home_income_per": 2,
    # Scaled province income (rule `scenario_rules.income_scale`, 5 points a unit; balance
    # round): every province pays. Capitals 10, the other victory cities and rich provinces 5
    # (the whole-unit values above times 5), recruiting towns 2, every other province 1
    # (`province_points_default`); plus 2 points per home province held.
    "province_points": {},
    "home_points": 2,
    # Fortresses and mountain strongholds (rule `scenario_rules.fortresses`; balance round):
    # walls fight as extra defending infantry in every battle for the territory.
    "fortresses": {
        "Switzerland": {"name": "the Alps", "walls": 3},
        # Fortress lines serve only their home nation (`home_only`): Austria's Bohemian line
        # (Theresienstadt, Josefstadt, Olmütz) and Komárom on the Danube; Prussia's Magdeburg on
        # the Elbe; France's Vauban belt (Metz and Strasbourg, Lille). Tried and dropped (too
        # strong for Prussia, at Russia's cost): the Silesian fortresses, Küstrin and Kolberg.
        "Bohemia": {"name": "Theresienstadt and Olmütz", "walls": 2, "home_only": True},
        "Hungary": {"name": "Komárom", "walls": 2, "home_only": True},
        "Saxony": {"name": "Magdeburg", "walls": 2, "home_only": True},
        "Champagne and Lorraine": {"name": "Metz and Strasbourg", "walls": 2, "home_only": True},
        "Brabant and Flanders": {"name": "Lille", "walls": 2, "home_only": True},
    },
    "nations": [
        _nation("France", "#2c4f9e", {
            "Île-de-France and Picardy": 11, "Brabant and Flanders": 9, "Lombardy-Venetia": 8, "Aquitaine": 1,
            "Brittany and Normandy": 1, "Burgundy and Lyonnais": 1, "Champagne and Lorraine": 1, "Languedoc": 1,
            "Provence and Corsica": 1, "Holland": 2, "Piedmont": 2},
            marshals=[("Napoleon", "Île-de-France and Picardy", 9), ("Davout", "Brabant and Flanders", 7),
                      ("Masséna", "Lombardy-Venetia", 6)],
            ships=[("fleet", "Bay of Biscay", 1)]),
        _nation("Britain", "#c0392b", {
            "Southern England": 9, "Northern England": 5, "Scotland": 2, "Ireland": 1, "Wales": 1},
            # Stuart (Maida, 1806): Britain's third marshal, with an army of 3 in Southern England
            # (rules round 3; Southern England 7 -> 9 units; not in Ireland, so Irish revolts stay possible).
            marshals=[("Wellington", "Southern England", 5), ("Moore", "Northern England", 4), ("Stuart", "Southern England", 3)],
            ships=[("fleet", "English Channel", 2), ("transport", "English Channel", 2), ("fleet", "North Sea", 1),
                   ("fleet", "North Atlantic", 1)],
            # Domestic unrest (rule `scenario_rules.unrest`; docs/europe.md, "Domestic unrest").
            unrest={"rebels": "Radicals", "rise": 1, "leader_rise": 1, "threshold": 6, "armies": 3}),
        _nation("Austria", "#d8b04a", {
            "Austria": 9, "Bohemia": 9, "Illyria": 6, "Hungary": 4, "Transylvania": 2},
            marshals=[("Archduke Charles", "Austria", 7), ("Mack", "Bohemia", 7), ("Archduke John", "Illyria", 5)]),
        _nation("Prussia", "#3b4650", {
            "Brandenburg": 7, "Pomerania and Posen": 6, "Saxony": 6, "East Prussia": 2, "Silesia": 2, "Warsaw": 1},
            marshals=[("Brunswick", "Brandenburg", 5), ("Blücher", "Pomerania and Posen", 5),
                      ("Hohenlohe", "Saxony", 4)]),
        _nation("Russia", "#2e7d4f", {
            "White Russia": 7, "Lithuania": 7, "Kyiv and Volhynia": 8, "Ingria": 3, "Livonia": 3, "Muscovy": 4,
            "Crimea and the Steppe": 2},
            marshals=[("Kutuzov", "White Russia", 5), ("Bagration", "Lithuania", 5),
                      ("Bennigsen", "Kyiv and Volhynia", 6)],
            ships=[("fleet", "Baltic Sea", 1)],
            reform={"penalty": 2, "cost": 6}),
        _nation("Spain", "#e2a13b", {
            "Andalusia": 5, "León and Galicia": 4, "Aragon and Catalonia": 4, "New Castile": 2, "Portugal": 2,
            "Morocco": 1},
            marshals=[("Castaños", "Andalusia", 4), ("Blake", "León and Galicia", 3),
                      ("Palafox", "Aragon and Catalonia", 3)],
            ships=[("fleet", "Iberian Atlantic", 1), ("fleet", "Western Mediterranean", 1)]),
        _nation("Ottomans", "#1f8a8a", {
            "Rumelia": 7, "Anatolia": 6, "Albania and Epirus": 5, "Macedonia": 2, "Greece": 2, "Serbia": 2,
            "Moldavia": 1, "Wallachia": 1},
            marshals=[("Mustafa Bayraktar", "Rumelia", 5), ("Kör Yusuf Pasha", "Anatolia", 4),
                      ("Ali Pasha", "Albania and Epirus", 4)],
            # No reform penalty since preset round 4 (user decision; it was -1 income until 4 points
            # were paid); the Janissary decay (politics, below) stays.
            ships=[("fleet", "Aegean Sea", 1)]),
        _minor("Sweden", "#8c8c8c", {"Sweden": 3, "Finland": 2},
               goal={"targets": ["Norway"], "ratio": 2.0, "max_extra": 1}),
        _minor("Denmark", "#9a9a9a", {"Denmark": 3, "Norway": 2}),
        _minor("Hanover", "#a6a6a6", {"Westphalia and Hanover": 3}),
        _minor("Bavaria", "#858585", {"Bavaria": 4, "Baden and the Palatinate": 3}),
        _minor("Switzerland", "#b0b0b0", {"Switzerland": 3}),
        _minor("Papal States", "#939393", {"Papal States": 2, "Tuscany": 2}),
        _minor("Naples", "#7c7c7c", {"Naples": 3, "Sicily": 3}),
        _minor("Sardinia", "#a0a0a0", {"Sardinia": 2}),
        # The rebel seat of Britain's unrest: no territories, asleep until a revolt.
        _minor("Radicals", "#a08a8f", {}),
    ],
}


# ---- Phase 5b: nation mechanics (docs/europe.md, "Nations (phase 5b)"). Kept in its own block
# (the scenario's `politics`) and its own rebel seats, appended after the minor powers, so it
# stays apart from the economy data (cities, province values). Every mechanic is a rule option
# (`RulesConfig::nations`), off by default; the rebel seats sleep until an uprising.
EUROPE_1805_REBELS = [
    _minor("Guerrillas", "#9c6b3c", {}),
    _minor("United Irishmen", "#4c9a63", {}),
    _minor("Tyroleans", "#7a6d58", {}),
    _minor("Serbs", "#8f4a55", {}),
]
_SPAIN_GUERRILLA = {"score": 0.15, "sympathy": "Spain", "rebels": "Guerrillas", "armies": 2}
EUROPE_1805_POLITICS = {
    # Rebel seats and the nation each sides with (a sympathy nation walking in takes the
    # territory without a fight, and half the partisans join it).
    "rebels": {"Radicals": {"sympathy": "France"}, "Guerrillas": {"sympathy": "Spain"},
               "United Irishmen": {"sympathy": "France"}, "Tyroleans": {"sympathy": "Austria"},
               "Serbs": {"sympathy": "Russia"}},
    # Territory -> chance per holder's turn of rising against anyone but the sympathy nation
    # (doubled when that nation is near), the rebel seat and the partisans raised.
    "resistance": {
        "Andalusia": _SPAIN_GUERRILLA, "León and Galicia": _SPAIN_GUERRILLA,
        "Aragon and Catalonia": _SPAIN_GUERRILLA, "New Castile": _SPAIN_GUERRILLA,
        "Portugal": dict(_SPAIN_GUERRILLA, score=0.1),
        "Ireland": {"score": 0.05, "sympathy": "France", "rebels": "United Irishmen", "armies": 2},
        # The Tyrol (ceded to Bavaria in 1805) stands in the Bavaria territory.
        "Bavaria": {"score": 0.05, "sympathy": "Austria", "rebels": "Tyroleans", "armies": 2},
        "Serbia": {"score": 0.05, "sympathy": "Russia", "rebels": "Serbs", "armies": 2},
        # Balance round: the Danubian principalities (under Russian occupation 1806-12) and
        # Greece also lean to Russia (Russia-Ottoman friction).
        "Wallachia": {"score": 0.05, "sympathy": "Russia", "rebels": "Serbs", "armies": 2},
        "Moldavia": {"score": 0.05, "sympathy": "Russia", "rebels": "Serbs", "armies": 2},
        "Greece": {"score": 0.05, "sympathy": "Russia", "rebels": "Serbs", "armies": 2},
    },
    # Britain's unrest under the generic system: +1 a turn, +1 more as income leader or when
    # not holding all home (the larger, or both with `nations.unrest_add`), +1 more with French
    # troops holding British home territory.
    "unrest": {"Britain": {"rebels": "Radicals", "rise": 1, "leader_rise": 1, "home_rise": 1, "invader_rise": 1,
                           "threshold": 6, "armies": 3}},
    # Historical starting relationships (β offsets, row toward column; `nations.relations`).
    "relations": {
        "Austria": {"Prussia": 0.1, "Britain": 0.2, "Russia": 0.2, "France": -0.1},
        "Prussia": {"Austria": 0.1},
        "Britain": {"Austria": 0.2, "Russia": 0.2, "France": -0.3},
        "Russia": {"Britain": 0.2, "Austria": 0.2, "France": -0.1},
        "France": {"Britain": -0.3, "Spain": 0.1},
        "Spain": {"France": 0.2},
    },
    "subsidisers": ["Britain"],
    # Edge-nation decay: an income penalty until reformed (like Russia's and the Ottomans' own
    # reforms). Spain's Bourbon decay (phase 5b: 1 for 4; balance round: 3 for 15, more than two
    # turns' income, so it must save with the treasury) and the Ottomans' Janissary decay
    # (balance round: 2 for 10, after their Nizam-i Cedid reform).
    "decay": {"Spain": {"penalty": 3, "cost": 15}, "Ottomans": {"penalty": 2, "cost": 10}},
    # Reform after defeat (Prussia after Jena, Austria after 1805): unlocked by losing the
    # capital or half the starting armies.
    "defeat_reform": {
        "Austria": {"capital": "Austria", "army_drop": 0.5, "income": 1, "militia": 4, "cost": 3},
        "Prussia": {"capital": "Brandenburg", "army_drop": 0.5, "income": 1, "militia": 4, "cost": 3},
    },
    # Treaties (`nations.treaties`; balance round): pairs at peace through round `rounds`
    # (no attacks, marches or landings on each other). The Third Coalition (Austria and Russia,
    # 1805); the Treaty of Potsdam (Prussia and Russia, November 1805); the German truce (Austria and Prussia: Basel 1795 kept Prussia out of the wars
    # until 1806); the Peace of Sistova (Austria and the Ottomans, 1791: they did not fight
    # again in this era); Prussia's neutrality toward France (Basel, then Schönbrunn, 1805);
    # and France's alliance with Spain (San Ildefonso, 1796, until 1808).
    "treaties": [
        {"name": "the Third Coalition", "nations": ["Austria", "Russia"], "rounds": 6},
        {"name": "the German truce", "nations": ["Austria", "Prussia"], "rounds": 6},
        {"name": "the Peace of Sistova", "nations": ["Austria", "Ottomans"], "rounds": 4},
        {"name": "the Treaty of Potsdam", "nations": ["Prussia", "Russia"], "rounds": 6},
        {"name": "the Peace of Basel", "nations": ["France", "Prussia"], "rounds": 6},
        {"name": "the Treaty of San Ildefonso", "nations": ["France", "Spain"], "rounds": 4},
    ],
    # Breakable treaties (`nations.breakable`; diplomacy round): the rebel seat a quiet unrest
    # track hands a revolted home territory to, for each major power without a track of its own
    # (Britain has the Radicals). Seats whose sympathy is not the nation, so a revolt is not
    # undone for free by liberation: afrancesados and Decembrist-style radicals (Spain,
    # Russia), Serbs in the Habsburg and Ottoman Balkans, Tyroleans (pro-Austrian) in Prussia,
    # and the Guerrillas standing in for the Chouans in France.
    "unrest_rebels": {"France": "Guerrillas", "Austria": "Serbs", "Prussia": "Tyroleans", "Russia": "Radicals",
                      "Spain": "Radicals", "Ottomans": "Serbs"},
    # Unrest for passivity (`nations.passive_unrest`): Britain's unrest rises after a turn in
    # which France led and Britain did nothing against it.
    "passive": {"Britain": {"against": "France", "rise": 1}},
}
# Scaled province points: the whole-unit values times 5, recruiting towns 2, the rest 1.
EUROPE_1805["province_points"] = dict(
    {t: 2 for t in EUROPE_1805["cities"]},
    **{t: 5 * v for t, v in EUROPE_1805["province_values"].items() if v > 0})
EUROPE_1805["nations"] += EUROPE_1805_REBELS
EUROPE_1805["politics"] = EUROPE_1805_POLITICS


def europe(src_dir, out_dir):
    m = json.load(open(os.path.join(src_dir, "europe-napoleonic.json")))
    ids = {t["name"]: t["id"] for t in m["territories"]}
    drop = {tuple(sorted((ids[a], ids[b]))) for a, b in EUROPE_DROP}
    before = len(m["adjacency"])
    m["adjacency"] = [e for e in m["adjacency"] if tuple(sorted(e)) not in drop]
    assert before - len(m["adjacency"]) == len(drop), "a dropped lane was not in the map"
    sid = {name: i for i, (name, *_rest) in enumerate(EUROPE_SEAS)}
    m["seas"] = [{"id": i, "name": n, "x": x, "y": y} for i, (n, x, y, _) in enumerate(EUROPE_SEAS)]
    m["coasts"] = sorted([ids[t], i] for i, (_, _, _, ts) in enumerate(EUROPE_SEAS) for t in ts)
    m["sea_adjacency"] = sorted(sorted([sid[a], sid[b]]) for a, b in EUROPE_SEA_ADJ)
    m["id"] = "europe-naval"
    m["name"] = "Europe (naval)"
    m["scenarios"] = {"1805": EUROPE_1805}
    write(m, out_dir)
    shapes = json.load(open(os.path.join(src_dir, "europe-napoleonic.shapes.json")))
    shapes["id"] = "europe-naval"
    with open(os.path.join(out_dir, "europe-naval.shapes.json"), "w") as f:
        json.dump(shapes, f, separators=(",", ":"))


def write(m, out_dir):
    path = os.path.join(out_dir, m["id"] + ".json")
    with open(path, "w") as f:
        json.dump(m, f, indent=1, ensure_ascii=False)
        f.write("\n")
    print(f"{path}: {len(m['territories'])} territories, {len(m['regions'])} regions, {len(m['seas'])} seas, "
          f"{len(m['adjacency'])} land edges, {len(m['coasts'])} coasts")


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--out", default="maps")
    ap.add_argument("--only-europe", action="store_true", help="rebuild europe-naval only")
    a = ap.parse_args()
    for spec, seed in ([] if a.only_europe else SPECS):
        write(build(spec, seed), a.out)
    europe("maps", a.out)


if __name__ == "__main__":
    main()
