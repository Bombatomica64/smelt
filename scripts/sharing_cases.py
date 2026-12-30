"""The cases of proofs/cases/sharing.json as equations of the AnTT modules Settled and Fewest."""

STEPS = ("fresh", "change", "look", "site", "call", "part", "ends")
ANSWERS = {"valid": "true", "clash": "false"}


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

    def site(self, text):
        """The number of a new site."""
        if text in self.sites:
            raise ValueError(f"two sites are called `{text}`")
        self.sites[text] = len(self.sites)
        return self.sites[text]

    def step(self, entry):
        """A step as (kind, the place it fills, the name it fills, the names it uses, what else it says).

        That is the function a call calls, and the sites whose parts `ends` says may be written.
        """
        kind = entry[0]
        if kind == "fresh":
            [_, name] = entry
            # The places of new values are numbered apart from the sites.
            self.places += 1
            return kind, 1000 + self.places, self.name(name), [], None
        if kind in ("change", "look"):
            [_, name] = entry
            return kind, None, None, [self.name(name)], None
        if kind == "site":
            [_, site, filled, used] = entry
            return kind, self.site(site), self.name(filled), [self.name(used)], None
        if kind == "part":
            [_, site, filled, used] = entry
            return kind, self.site(site), self.name(filled), [self.name(used)], None
        if kind == "ends":
            [_, sites] = entry
            # A step may come before the sites it names, in a loop.
            return kind, None, None, [], sites
        if kind == "call":
            [_, function, arguments] = entry
            return kind, None, None, [self.name(name) for name in arguments], function
        raise ValueError(f"no step `{kind}`, only {STEPS}")

    def live(self):
        """The names used from the start of each block on."""
        found = [set() for _ in self.blocks]
        while True:
            before = [set(entry) for entry in found]
            for index, (steps, following) in enumerate(self.blocks):
                later = set().union(*(found[k] for k in following)) if following else set()
                for _, _, filled, used, _ in reversed(steps):
                    later = (later - {filled}) | set(used)
                found[index] = later
            if found == before:
                return found

    def may(self, copies):
        """Where each reference may point at the start of each block, as (name, cell)."""
        found = [set() for _ in self.blocks]
        while True:
            before = [set(entry) for entry in found]
            for index, (steps, following) in enumerate(self.blocks):
                points = set(found[index])
                for kind, place, filled, used, _ in steps:
                    points = self.after(points, kind, place, filled, used, copies)
                for k in following:
                    found[k] |= points
            if found == before:
                return found

    def after(self, points, kind, place, filled, used, copies):
        """Where the references may point after one step."""
        if filled is None or filled in self.owns:
            return points
        if kind == "fresh" or place in copies:
            cells = {("temp", place)}
        elif used[0] in self.owns:
            cells = {("slot", used[0])}
        else:
            cells = {cell for name, cell in points if name == used[0]}
        if kind == "part" and place not in copies:
            # What the caller lent is one cell here, whichever it is. A guard that
            # would be reached through itself has a clash, and no further cell.
            cells |= set() if used[0] in self.owns else {("outer", 0)}
            cells = {("kept", filled, place, cell) for cell in cells if not self.rests(cell, filled)}
        return {(name, cell) for name, cell in points if name != filled} | {(filled, cell) for cell in cells}

    @staticmethod
    def rests(cell, name):
        """Whether what is read in the cell needs the variable of the name."""
        while cell[0] == "kept":
            if cell[1] == name:
                return True
            cell = cell[3]
        return cell == ("slot", name)

    @staticmethod
    def cell(entry):
        """A cell, as AnTT writes it."""
        kind, *numbers = entry
        if kind == "kept":
            [guard, site, inner] = numbers
            return f"(Sharing.kept {guard} {site} {Body.cell(inner)})"
        return f"(Sharing.{kind} {numbers[0]})"

    def render(self):
        """The body as an AnTT list of blocks."""
        def step(entry):
            kind, place, filled, used, other = entry
            if kind == "call":
                return f"Sharing.call {other} {listed(list(map(str, used)))}"
            if kind == "ends":
                return f"Sharing.ends {listed([str(self.sites[site]) for site in other])}"
            numbers = [number for number in (place, filled, *used) if number is not None]
            path = {"change": ["[]"], "look": ["[]"], "part": ["[ Sharing.behind ]"]}.get(kind, [])
            return " ".join([f"Sharing.{kind}", *map(str, numbers), *path])
        return listed([f"({listed([step(entry) for entry in steps])}, {listed(list(map(str, following)))})"
                       for steps, following in self.blocks])


def render(case):
    """The AnTT type of one case of sharing.json."""
    sites = {}
    bodies = [Body(entry, sites) for entry in case["functions"]]
    copies = {sites[site] for site in case["copies"]}
    program = listed([body.render() for body in bodies])
    owners = listed([listed([str(name) for name in sorted(body.owns)]) for body in bodies])
    live = listed([listed([listed(list(map(str, sorted(names)))) for names in body.live()]) for body in bodies])
    may = listed([listed([listed([f"({name}, {Body.cell(cell)})" for name, cell in sorted(points, key=repr)])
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
            f" × (Fewest.cost {weights} (λ s. Settled.has s {listed(list(map(str, sorted(copies))))}) {counted} ≡ {case['fewest']})",
            "(refl, refl, refl, refl)")
