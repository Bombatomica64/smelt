// Literals of more constants than are written one by one (`emitter/constant_literal.rs`).
// Each function is called, its result is changed, and it is called again: the second
// result is a new container with the entries of the source.

function plants(): string[] {
  return [
    "amber", "birch", "cedar", "dune", "elm",
    "fern", "grove", "heath", "iris", "juniper",
    "kelp", "larch", "maple", "nettle", "oak",
    "pine", "quince", "reed", "sage", "thyme",
    "amber", "\uD83D", "caf\u00e9 \"quoted\"", "",
  ];
}

// Only read and appended to here, so it never leaves the function.
function counted(extra: string): number {
  const all: string[] = [
    "amber", "birch", "cedar", "dune", "elm",
    "fern", "grove", "heath", "iris", "juniper",
    "kelp", "larch", "maple", "nettle", "oak",
    "pine", "quince", "reed", "sage", "thyme",
  ];
  all.push(extra);
  let letters = 0;
  for (const one of all) letters += one.length;
  return letters;
}

function weights(): number[] {
  return [
    3, 1, 4, 1, 5, 9, 2, 6, 5, 3,
    5, 8, 9, 7, 0.5, 2, 1e21, 0.25, 0,
  ];
}

function signed(): number[] {
  return [
    3, -1, 4, -1, 5, -9, 2, -6, 5, -3,
    5, -8, 9, -7, 0.5, -2, 1e21, -0.25, -0,
  ];
}

function flags(): boolean[] {
  return [
    true, false, false, true, false, false, true, false, false,
    true, false, false, true, false, false, true, false, false,
  ];
}

function names(): Set<string> {
  return new Set<string>([
    "thyme", "sage", "reed", "quince", "pine",
    "oak", "nettle", "maple", "larch", "kelp",
    "juniper", "iris", "heath", "grove", "fern",
    "elm", "dune", "cedar", "birch", "amber",
    "amber", "\uDE00",
  ]);
}

function codes(): Set<number> {
  return new Set<number>([
    0, 7, 14, 2, 9, 16, 4, 11, 18, 6,
    13, 1, 8, 15, 3, 10, 17, 5, 12, 7,
  ]);
}

// The second `amber` keeps the place of the first and has its own value.
function heights(): Map<string, number> {
  return new Map<string, number>([
    ["amber", 0], ["birch", 1], ["cedar", 2], ["dune", 3],
    ["elm", 4], ["fern", 5], ["grove", 6], ["heath", 7],
    ["iris", 8], ["juniper", 9], ["kelp", 10], ["larch", 11],
    ["maple", 12], ["nettle", 13], ["oak", 14], ["pine", 15],
    ["quince", 16], ["reed", 17], ["sage", 18], ["thyme", 19],
    ["amber", 100], ["\uD83D", 200],
  ]);
}

function statuses(): Map<number, string> {
  return new Map<number, string>([
    [200, "amber"], [213, "birch"], [206, "cedar"], [219, "dune"],
    [212, "elm"], [205, "fern"], [218, "grove"], [211, "heath"],
    [204, "iris"], [217, "juniper"], [210, "kelp"], [203, "larch"],
    [216, "maple"], [209, "nettle"], [202, "oak"], [215, "pine"],
    [208, "quince"], [201, "reed"], [214, "sage"], [207, "thyme"],
    [200, "last"],
  ]);
}

// The names that are whole numbers come first, from the smallest.
function translations(): Record<string, string> {
  return {
    amber: "rebma", birch: "hcrib", cedar: "radec", dune: "enud",
    elm: "mle", fern: "nref", grove: "evorg", heath: "htaeh",
    iris: "siri", juniper: "repinuj", kelp: "plek", larch: "hcral",
    maple: "elpam", nettle: "eltten", oak: "kao", pine: "enip",
    quince: "ecniuq", reed: "deer", sage: "egas", thyme: "emyht",
    "10": "ten", "9": "nine", "lone": "\uD83D",
  };
}

function reasons(): Record<number, string> {
  return {
    500: "amber", 497: "birch", 494: "cedar", 491: "dune",
    488: "elm", 485: "fern", 482: "grove", 479: "heath",
    476: "iris", 473: "juniper", 470: "kelp", 467: "larch",
    464: "maple", 461: "nettle", 458: "oak", 455: "pine",
    452: "quince", 449: "reed", 446: "sage", 443: "thyme",
  };
}

type Kind = "tree" | "herb" | "water";
function kinds(): Record<string, Kind> {
  return {
    amber: "water", birch: "water", cedar: "water", dune: "herb",
    elm: "tree", fern: "herb", grove: "water", heath: "water",
    iris: "herb", juniper: "herb", kelp: "herb", larch: "water",
    maple: "water", nettle: "tree", oak: "tree", pine: "herb",
    quince: "tree", reed: "herb", sage: "herb", thyme: "water",
  };
}

// One entry is computed, so the entries are written one by one.
function mixed(extra: string): string[] {
  return [
    "amber", "birch", "cedar", "dune", "elm",
    "fern", "grove", "heath", "iris", "juniper",
    "kelp", "larch", "maple", "nettle", "oak",
    "pine", "quince", "reed", "sage", "thyme",
    extra,
  ];
}

function shown(text: string): string {
  return JSON.stringify(text);
}

for (let round = 0; round < 2; round++) {
  const list = plants();
  console.log(list.length, list.map(shown).join(" "));
  list[0] = "changed";
  list.push("added");

  console.log(counted("x".repeat(round)));

  const numbers = weights();
  console.log(numbers.join(" "));
  numbers[1] = 99;
  numbers.pop();

  const negatives = signed();
  console.log(negatives.join(" "), Object.is(negatives[18], -0));
  negatives[18] = 7;

  const booleans = flags();
  console.log(booleans.join(" "));
  booleans.reverse();

  const set = names();
  console.log(set.size, [...set].map(shown).join(" "));
  set.delete("amber");
  set.add("added");

  const numberSet = codes();
  console.log(numberSet.size, [...numberSet].join(" "));
  numberSet.clear();

  const map = heights();
  console.log(map.size, [...map].map(([key, value]) => shown(key) + "=" + value).join(" "));
  map.set("birch", -1);
  map.delete("amber");

  const numberMap = statuses();
  console.log(numberMap.size, [...numberMap].map(([key, value]) => key + "=" + value).join(" "));
  numberMap.delete(200);

  const record = translations();
  console.log(Object.keys(record).map((key) => key + "=" + shown(record[key])).join(" "));
  record["amber"] = "changed";
  delete record["birch"];
  record["zebra"] = "added";

  const byNumber = reasons();
  console.log(Object.keys(byNumber).join(" "), byNumber[500], byNumber[443]);
  byNumber[500] = "changed";

  const byKind = kinds();
  console.log(Object.entries(byKind).map(([key, kind]) => key + "=" + kind).join(" "));
  byKind["amber"] = "water";

  console.log(mixed("r" + round).join(" "));
}
console.log(plants() === plants());
