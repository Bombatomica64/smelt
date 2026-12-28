// A property that holds a value its declared type does not have, read where any value will do.
interface Mixed { [key: string]: number | string | boolean | number[] | undefined; count: number; flag: boolean; }
interface Plain { v: number; w: string; ok: boolean }
interface Wide { v: number | string | null | Date; w: string | number[]; ok: boolean | string }
function key(n: string): string { return n; }
function any(x: unknown): string { return typeof x + ":" + String(x); }
function wide(x: number | string | boolean | number[] | undefined): string { return "w" + x; }
function attempt(name: string, f: () => unknown): void {
  try { console.log(name, f()); } catch (e) { console.log(name, e instanceof TypeError ? "TypeError" : "other"); }
}
function show(m: Mixed): void {
  console.log(m.count, String(m.count), `${m.count}!`, m.count + "x", typeof m.count);
  const u: unknown = m.count; const w: number | string | boolean | number[] | undefined = m.count;
  console.log(u, w, any(m.count), JSON.stringify(m.count), JSON.stringify([m.count === 5, m.count == 5, m.count !== 5, m.count != 5]));
  console.log(typeof m.count === "number", typeof m.count !== "string", m.count === undefined, m.count == null, Array.isArray(m.count));
  console.log(m.count ? "yes" : "no", !m.count, m.count || 3, m.count ?? 4, m.flag ? "on" : "off", !m.flag, m.flag && "both");
  console.log(Boolean(m.count), Number(m.count), Object.is(m.count, 5), true ? m.count : 1);
  if (typeof m.count === "number") { console.log("a number"); } else { console.log("not a number"); }
  switch (typeof m.count) { case "number": console.log("n"); break; case "string": console.log("s"); break; default: console.log("d"); }
  attempt("wider", () => wide(m.count));
  try { const s: number | string | boolean | number[] | undefined = m.count; console.log("slot", s); } catch (e) { console.log("slot", e instanceof TypeError); }
  try { console.log("arg", wide(m.count), m.count); } catch (e) { console.log("arg", e instanceof TypeError); }
  try { const list: (number | string | boolean | number[] | undefined)[] = [m.count, m.count ? m.count : "none"]; console.log(list); } catch (e) { console.log("list", e instanceof TypeError); }
  try { const c: number | string | boolean | number[] | undefined = m.count ? m.count : "low"; console.log("sel", c); } catch (e) { console.log("sel", e instanceof TypeError); }
  try { if (m.count === 5) console.log("five"); else if (m.flag) console.log("flag"); else console.log("neither"); } catch (e) { console.log("if"); }
}
const m: Mixed = { count: 5, flag: true };
show(m); m[key("count")] = "five"; m[key("flag")] = ""; show(m);
m[key("count")] = [1, 2]; m[key("flag")] = 1; show(m);
m[key("count")] = true; show(m);
delete m[key("count")]; delete m[key("flag")]; show(m);
m.count = 0; m.flag = false; show(m);
const p: Plain = { v: 1, w: "a", ok: true };
function spoil(o: Wide, v: number | string | null | Date, w: string | number[], ok: boolean | string): void { o.v = v; o.w = w; o.ok = ok; }
function plain(o: Plain): void {
  console.log(typeof o.v, typeof o.w, typeof o.ok, o.v === null, o.v == null, Array.isArray(o.w), o.w || "empty", o.ok ? 1 : 2, o.ok === true);
  const d: unknown = o.v; console.log(d instanceof Date, `${o.w}|${o.ok}`, o.w === "a", o.w == "1,2");
}
plain(p); spoil(p, "s", [1, 2], "no"); plain(p); spoil(p, null, "", ""); plain(p); spoil(p, 7, "b", false); plain(p);
