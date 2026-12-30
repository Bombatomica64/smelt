"""The cases of proofs/cases/sharing.json as equations of the AnTT modules Settled and Fewest."""

STEPS = ("fresh", "change", "store", "look", "site", "call", "part", "ends")
ANSWERS = {"valid": "true", "clash": "false"}
# How many fields into a cell a note says exactly where a reference points. Further in it stands for all of it.
EXACT_FIELDS = 3


def listed(items):
    """An AnTT list."""
    return f"[ {', '.join(items)} ]" if items else "[]"


class Body:
    """One function of a case, with its names as numbers: the parameters first."""

    def __init__(self, entry, sites):
        self.names, self.sites, self.places = {}, sites, 0
        for param in entry.get("params", []):
            self.name(param)
        self.blocks = [([self.step(step) for step in steps], following) for steps, following in entry["blocks"]]
        if any(k not in range(len(self.blocks)) for _, following in self.blocks for k in following):
            raise ValueError("a block goes on to one that is not there")
        self.owns = {self.name(name) for name in entry["owns"]}

    def name(self, text):
        """The number of a name."""
        return self.names.setdefault(text, len(self.names))

    def part(self, text):
        """A part of the value of a name, `x.0.1`: the number of the name and those of the fields."""
        name, *fields = text.split(".")
        return self.name(name), tuple(map(int, fields))

    def site(self, text):
        """The number of a new site."""
        if text in self.sites:
            raise ValueError(f"two sites are called `{text}`")
        self.sites[text] = len(self.sites)
        return self.sites[text]

    def step(self, entry):
        """A step as (kind, the place it fills, the name it fills, the parts it reads or writes, what else it says).

        That is the function a call calls, and the sites that `ends` says may be written.
        """
        kind = entry[0]
        if kind == "fresh":
            [_, name] = entry
            # The places of new values are numbered apart from the sites.
            self.places += 1
            return kind, 1000 + self.places, self.name(name), [], None
        if kind in ("change", "store", "look"):
            [_, part] = entry
            return kind, None, None, [self.part(part)], None
        if kind in ("site", "part"):
            [_, site, filled, read] = entry
            return kind, self.site(site), self.name(filled), [self.part(read)], None
        if kind == "ends":
            [_, sites] = entry
            # A step may come before the sites it names, in a loop.
            return kind, None, None, [], sites
        if kind == "call":
            [_, function, arguments] = entry
            return kind, None, None, [(self.name(name), ()) for name in arguments], function
        raise ValueError(f"no step `{kind}`, only {STEPS}")

    @staticmethod
    def before(entry, later):
        """What is used from a step on, as regions: a name, a path, the paths left out, and whether it is only the path itself."""
        kind, _, filled, parts, _ = entry
        if kind == "store":
            [(name, path)] = parts
            parts, gone = [], (name, path)
            used = {(name, path[:length], frozenset(), True) for length in range(len(path))}
        else:
            gone = None if filled is None else (filled, ())
            used = {(name, path, frozenset(), False) for name, path in parts}
        left = set()
        for name, path, but, single in later:
            if gone is None or gone[0] != name:
                left.add((name, path, but, single))
            elif path[:len(gone[1])] != gone[1]:
                left.add((name, path, but | {gone[1]}, single))
        return left | used

    def live(self):
        """What is used from the start of each block on."""
        found = [set() for _ in self.blocks]
        while True:
            before = [set(entry) for entry in found]
            for index, (steps, following) in enumerate(self.blocks):
                later = set().union(*(found[k] for k in following)) if following else set()
                for entry in reversed(steps):
                    later = self.before(entry, later)
                found[index] = later
            if found == before:
                return found

    def may(self, copies):
        """Where each reference may point at the start of each block, as (name, cell, whether it may be further in)."""
        found = [set() for _ in self.blocks]
        while True:
            before = [set(entry) for entry in found]
            for index, (steps, following) in enumerate(self.blocks):
                points = set(found[index])
                for entry in steps:
                    points = self.after(points, entry, copies)
                for k in following:
                    found[k] |= points
            if found == before:
                return found

    def after(self, points, entry, copies):
        """Where the references may point after one step."""
        kind, place, filled, parts, _ = entry
        if filled is None or filled in self.owns:
            return points
        if kind == "fresh" or place in copies:
            spots = {(("temp", place), False)}
        else:
            [(name, path)] = parts
            spots = ({(("slot", name), False)} if name in self.owns
                     else {(cell, deep) for other, cell, deep in points if other == name})
            # What the caller lent is one cell here, whichever it is. A guard that
            # would be reached through itself has a clash, and no further cell.
            if kind == "part":
                spots |= set() if name in self.owns else {(("outer", 0), True)}
                spots = {spot for spot in spots if not self.rests(spot[0], filled)}
            spots = {self.inner(*spot, path) for spot in spots}
            if kind == "part":
                spots = {(("kept", filled, place, cell), False) for cell, _ in spots}
        return {point for point in points if point[0] != filled} | {(filled, *spot) for spot in spots}

    @staticmethod
    def inner(cell, deep, path):
        """The part of what is in the cell, and whether it may be further in."""
        for field in path:
            around, fields = cell, 0
            while around[0] == "inside":
                around, fields = around[-1], fields + 1
            deep = deep or fields == EXACT_FIELDS
            cell = cell if deep else ("inside", field, cell)
        return cell, deep

    @staticmethod
    def rests(cell, name):
        """Whether what is read in the cell needs the variable of the name."""
        while cell[0] in ("kept", "inside"):
            if cell[0] == "kept" and cell[1] == name:
                return True
            cell = cell[-1]
        return cell == ("slot", name)

    @staticmethod
    def cell(entry):
        """A cell, as AnTT writes it."""
        kind, *numbers = entry
        if kind in ("kept", "inside"):
            *numbers, inner = numbers
            return f"(Sharing.{kind} {' '.join(map(str, numbers))} {Body.cell(inner)})"
        return f"(Sharing.{kind} {numbers[0]})"

    @staticmethod
    def spot(entry):
        """Where a name may point, as AnTT writes it."""
        name, cell, deep = entry
        return f"record {{ name = {name}; deep = {str(deep).lower()}; cell = {Body.cell(cell)} }}"

    @staticmethod
    def region(entry):
        """What is used of a name, as AnTT writes it."""
        name, path, but, single = entry
        left_out = listed([listed(list(map(str, out))) for out in sorted(but)])
        return (f"record {{ name = {name}; single = {str(single).lower()}; path = {listed(list(map(str, path)))};"
                f" but = {left_out} }}")

    def render(self):
        """The body as an AnTT list of blocks."""
        def step(entry):
            kind, place, filled, parts, other = entry
            if kind == "call":
                return f"Sharing.call {other} {listed([str(name) for name, _ in parts])}"
            if kind == "ends":
                return f"Sharing.ends {listed([str(self.sites[site]) for site in other])}"
            numbers = [str(number) for number in (place, filled) if number is not None]
            read = [text for name, path in parts for text in (str(name), listed(list(map(str, path))))]
            return " ".join([f"Sharing.{kind}", *numbers, *read])
        return listed([f"({listed([step(entry) for entry in steps])}, {listed(list(map(str, following)))})"
                       for steps, following in self.blocks])


def render(case):
    """The AnTT type of one case of sharing.json."""
    sites = {}
    bodies = [Body(entry, sites) for entry in case["functions"]]
    copies = {sites[site] for site in case["copies"]}
    program = listed([body.render() for body in bodies])
    owners = listed([listed([str(name) for name in sorted(body.owns)]) for body in bodies])
    live = listed([listed([listed([Body.region(entry) for entry in sorted(later, key=repr)])
                           for later in body.live()]) for body in bodies])
    may = listed([listed([listed([Body.spot(point) for point in sorted(points, key=repr)])
                          for points in body.may(copies)]) for body in bodies])
    answer = f"(Settled.answer {owners} {listed(list(map(str, sorted(copies))))})"
    checked = f"(Settled.settled {program} {answer} (Settled.notes {live} {may}) ≡ {ANSWERS[case['answer']]})"
    if "fewest" not in case:
        return checked, "refl"
    # The conflicts can be paid for one by one, and the answer costs what they add up to.
    weights = "λ s. " + "".join(f"cond (Bool.eqb s {sites[site]}) {weight} (" for site, weight in case.get("weights", {}).items())
    weights = f"({weights}1{')' * len(case.get('weights', {}))})"
    counted = listed(list(map(str, range(len(sites)))))
    packing = listed([f"({listed([str(sites[site]) for site in conflict])}, {amount})" for conflict, amount in case["conflicts"]])
    return (f"{checked} × (Fewest.packs {counted} {weights} {packing} ≡ true)"
            f" × (Fewest.total {packing} ≡ {case['fewest']})"
            f" × (Fewest.cost {weights} (λ s. Sharing.among s {listed(list(map(str, sorted(copies))))}) {counted} ≡ {case['fewest']})",
            "(refl, refl, refl, refl)")
