// A property written through its index signature holds a value its own type does
// not have. A fallback hands that value on as it is: `??`, `||`, `&&`, `?:`, on a
// property or on an optional chain, alone and inside one another.
interface Mixed { [key: string]: number | string; count: number }
interface Maybe { [key: string]: number | string | null | undefined; v?: number }
interface Named { [key: string]: number | string | undefined; name?: string }

function put(m: Mixed, key: string, value: number | string): void { m[key] = value; }
function putMaybe(m: Maybe, key: string, value: number | string | null): void { m[key] = value; }
function putNamed(m: Named, key: string, value: number | string): void { m[key] = value; }
function chosen(m: Maybe, there: boolean): Maybe | undefined { return there ? m : undefined; }
function wide(value: number | string): void { console.log("wide", value); }
function any(value: unknown): void { console.log("any", value); }

function maybe(title: string, m: Maybe, there: boolean): void {
  console.log(title, m.v ?? "none", m.v ?? 7, chosen(m, there)?.v ?? "none", chosen(m, there)?.v ?? 7);
  console.log(m.v || "none", m.v && "and", chosen(m, there)?.v || 9, chosen(m, there)?.v && "and");
  console.log(there ? m.v : "x", there ? chosen(m, there)?.v ?? 1 : 2, m.v ? "t" : "f");
  console.log(typeof (m.v ?? 0), typeof (m.v || 0), typeof (there ? m.v : 0), (m.v ?? 0) === 2);
  console.log(`${m.v ?? "none"}`, String(m.v ?? 0), (m.v ?? 0) || "z", (m.v || 2) && "z");
  any(m.v ?? 7);
  any(chosen(m, there)?.v ?? "none");
  wide(m.v ?? "none");
  wide(m.v || "none");
  wide(chosen(m, there)?.v ?? "none");
  wide(chosen(m, there)?.v || "none");
  const w: number | string = m.v ?? "none";
  const list = [m.v ?? "none"];
  console.log(w, list);
}

function named(title: string, m: Named, there: boolean): void {
  const seen: Named | undefined = there ? m : undefined;
  console.log(title, m.name ?? "none", m.name || "none", m.name && "and", seen?.name ?? "none");
}

function counted(title: string, m: Mixed, other: Maybe, there: boolean): void {
  console.log(title, m.count || 3, there && m.count, m.count && "and", (there ? m.count : 0) || "z");
  console.log((other.v ?? m.count) || "z", (other.v ?? m.count) ?? "z", other.v ?? m.count);
  wide(m.count || "none");
  wide((there && m.count) || "none");
  wide(there ? m.count : "x");
}

function maker(value: number | string | null): Maybe {
  const m: Maybe = { v: 1 };
  putMaybe(m, "v", value);
  return m;
}

const yes = Object.keys(maker(1)).length > 0;
maybe("plain", { v: 2 }, yes);
maybe("zero", { v: 0 }, yes);
maybe("absent", {}, yes);
maybe("no object", { v: 3 }, !yes);
maybe("text", maker("kept"), yes);
maybe("empty text", maker(""), yes);
maybe("null", maker(null), yes);
maybe("again a number", maker(5), yes);

const five: Named = {};
putNamed(five, "name", 5);
named("number", five, yes);
named("text", { name: "n" }, yes);
named("absent", {}, yes);
named("no object", five, !yes);

const texted: Mixed = { count: 1 };
put(texted, "count", "five");
counted("text", texted, {}, yes);
counted("plain", { count: 4 }, {}, yes);
counted("both", texted, maker("kept"), !yes);
counted("null", texted, maker(null), yes);

function guarded(m: Maybe, there: boolean): void {
  try {
    console.log(m.v ?? "none", chosen(m, there)?.v ?? "none", m.v || 1);
    wide(m.v ?? "none");
    wide(chosen(m, there)?.v || "none");
  } catch (error) {
    console.log("not here", error instanceof TypeError);
  }
}
guarded(maker("kept"), yes);
guarded({ v: 8 }, yes);
guarded(maker(null), yes);

// Another kind of value is no `T` that a program can tell, so a `T` is only read
// where the object keeps nothing; a use of any value needs none.
interface Slot<T> { [key: string]: unknown; v?: T }
function either<T>(slot: Slot<T>, there: boolean): T | string {
  const seen: Slot<T> | undefined = there ? slot : undefined;
  console.log("any", slot.v ?? "none", seen?.v ?? "none", slot.v || "none");
  return slot.v ?? "none";
}
console.log(either({ v: 1 }, yes), either<number>({}, yes), either({ v: "t" }, !yes));
