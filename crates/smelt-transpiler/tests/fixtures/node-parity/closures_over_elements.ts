interface Row { name: string; tags: string[] }
function rows(): Row[] { return [{ name: "a", tags: ["x", "y"] }, { name: "b", tags: ["z"] }]; }
function added(alias: Row[]): string { alias[0] = { name: "added", tags: [] }; return "-"; }
function reduced(items: Row[], alias: Row[]): string {
  let out = "";
  for (const item of items) out += ["p", "q"].reduce((all, tag) => all + tag + item.name, added(alias));
  return out;
}
function named(items: Row[], alias: Row[]): string {
  let out = "";
  for (const item of items) {
    const f = (tag: string): string => tag + item.name + item.tags.length;
    alias[1] = { name: "put", tags: [] };
    out += ["p", "q"].map(f).join();
  }
  return out;
}
function direct(items: Row[], alias: Row[]): string {
  let out = "";
  for (const item of items) {
    out += item.tags.map((tag) => tag + item.name).join() + "xax".replace(/a/g, (m) => m + item.name);
    if (alias.length > 1) alias.pop();
  }
  return out;
}
function kept(items: Row[], alias: Row[]): (() => string)[] {
  const made: (() => string)[] = [];
  for (const item of items) {
    made.push(() => item.name);
    alias[0] = { name: "gone", tags: [] };
  }
  return made;
}
function inLoop(items: Row[], alias: Row[]): string {
  let out = "";
  for (const item of items) {
    const f = (tag: string): string => tag + item.name;
    for (let i = 0; i < 2; i += 1) { out += ["r"].map(f).join(); alias[1] = { name: "n" + i, tags: [] }; }
  }
  return out;
}
function twice(items: Row[], alias: Row[]): string {
  let out = "";
  for (const item of items) {
    if (item.tags.length > 1) out += item.name;
    else out += ["p", "q"].reduce((all, tag) => all + tag + item.name, added(alias));
    if (item.name !== "b") out += ["s"].map((tag) => tag + item.name).join() + ["p", "q"].reduce((all, tag) => all + tag + item.name, added(alias));
  }
  return out;
}
function both(items: Row[], alias: Row[]): string {
  let out = "";
  for (const item of items) {
    out += ["s"].map((tag) => tag + item.name).join() + ["p", "q"].reduce((all, tag) => all + tag + item.name, added(alias));
  }
  return out;
}
function oneWay(items: Row[], alias: Row[]): string {
  let out = "";
  for (const item of items) {
    if (item.tags.length > 1) out += item.name;
    else out += ["p", "q"].reduce((all, tag) => all + tag + item.name, added(alias));
  }
  return out;
}
for (const run of [oneWay, twice, both, reduced, named, direct, inLoop]) { const r = rows(); console.log(run(r, r), r.length); }
const r = rows(); console.log(kept(r, r).map((f) => f()).join());
