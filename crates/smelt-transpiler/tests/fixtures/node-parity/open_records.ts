interface Mixed { [k: string]: string | number | undefined; count: number; name: string; opt?: number }
function key(...parts: string[]): string { return parts.join(""); }
const m: Mixed = { count: 1, name: "n", x: "y" };
m.count += 2; m["z"] = 9; m[key("cou", "nt")] = m.count + 1; m[key("na", "me")] = "changed";
console.log(m.count.toFixed(1), m.name.toUpperCase(), m.x, m.z, Object.keys(m).join());
// a named property filled in later, and integer keys
m.opt = 4; m.w = 1; m["7"] = 3; m["2"] = "two"; m["-1"] = "minus"; m["01"] = "text";
console.log(Object.keys(m).join(), JSON.stringify(m), "w" in m, "opt" in m, "q" in m, Object.hasOwn(m, "opt"));
// deleted and written again: last
delete m[key("cou", "nt")]; console.log(Object.keys(m).join(), m[key("count")], "count" in m);
m.count = 5; delete m.x; m.x = "again"; delete m.opt; console.log(Object.keys(m).join(), m.opt, JSON.stringify(m)); m.opt = 6; console.log(Object.keys(m).join());
for (const k in m) console.log(k, m[k]);
console.log(Object.entries(m).map(([k, v]) => `${k}=${v}`).join("&"), Object.values(m).join());
const { name: called, ...rest } = m; console.log(called, JSON.stringify(rest)); const c: Mixed = { ...m, z: 0, count: 8 }; console.log(JSON.stringify(c), m.z);
// a value the named property has no place for stays, and the next typed use throws
m[key("count")] = "text"; console.log(m[key("count")], JSON.stringify(m));
try { console.log(m.count.toFixed(1)); } catch (e) { console.log(e instanceof TypeError); }
m.count = 1; console.log(m.count + 1, m[key("count")]);
delete m[key("name")]; try { console.log(m.name.length); } catch (e) { console.log(e instanceof TypeError); }
console.log(m);
// the same object everywhere
const view: { count: number } = m; view.count = 50; const wide: { [k: string]: string | number | undefined } = m; wide.fresh = "f"; const any: unknown = m;
console.log(m["count"], m.fresh, wide.count, any === m, wide === m, Object.keys(wide).join() === Object.keys(m).join());
function put(o: Mixed, k: string, v: number): Mixed { o[k] = v; return o; } console.log(put(m, "by", 1) === m, m.by);
const list: Mixed[] = [m, { name: "b", count: 2 }]; list[1]!.extra = 1; console.log(JSON.stringify(list[1]), list.map((o) => Object.keys(o).length).join());
