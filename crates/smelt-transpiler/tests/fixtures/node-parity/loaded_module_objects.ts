import * as Direct from "./shapes.ts";
import * as Lit from "./lit.ts";
import * as Plain from "./plain.ts";

// Where a value of another type is wanted.
async function converted() {
  await import("./lit.ts").then((m: any) => console.log(m.a, m.o.n, m.f(2)));
  const loose: any = await import("./lit.ts");
  console.log(loose.a, loose.f(3));
  const kept: { a: string } = await import("./lit.ts");
  console.log(kept.a);
  const load: () => Promise<{ a: string; o: { n: number } }> = () => import("./lit.ts");
  console.log((await load()).a, (await load()).o.n);
  async function read(from: Promise<any>) { return (await from).a; }
  console.log(await read(import("./lit.ts")));
  const all: any[] = await Promise.all([import("./lit.ts")]);
  console.log(all[0].a);
  const table: Record<string, () => Promise<unknown>> = { m: () => import("./lit.ts") };
  console.log(((await table.m()) as { a: string }).a);
  const { m: part }: { m: { a: string } } = { m: await import("./lit.ts") };
  console.log(part.a);
  const list: { a: string }[] = [await import("./lit.ts")];
  console.log(list[0].a);
}
await converted();

// Each kind of export as a field.
async function members() {
  async function show(p: Promise<any>) {
    const m = await p;
    console.log(Object.keys(m).join());
    console.log(new m.Shape(3).area(), m.Shape.unit, m.pair("z").join("-"), await m.later(4), m.default("hey"), m.fixed, m.sizes.length);
  }
  await show(import("./shapes.ts"));
  const typed = await import("./shapes.ts");
  console.log(new typed.Shape(2).area(), typed.pair(1).length, typed.default("t"));
  const holder: { [k: string]: () => Promise<any> } = { shapes: () => import("./shapes.ts"), plain: () => import("./plain.ts") };
  for (const key of Object.keys(holder)) console.log(key, Object.keys(await holder[key]()).length);
  const a: any = await import("./shapes.ts");
  const b: any = Direct;
  console.log(a.fixed === b.fixed, b.default("d"));
  async function pick(name: string): Promise<{ fixed: number }> { return name === "x" ? import("./shapes.ts") : { fixed: 0 }; }
  console.log((await pick("x")).fixed, (await pick("y")).fixed);
  const fns: Array<(s: string) => string> = [(await import("./shapes.ts")).default];
  console.log(fns[0]("q"));
  console.log((await import("./shapes.ts")) === (await import("./shapes.ts")));
}
await members();

// One object for each module.
async function shared() {
  const a: any = await import("./lit.ts");
  const b: any = await import("./lit.ts");
  const c: any = Lit;
  console.log(a === b, a === c, c === c);
  const load: () => Promise<unknown> = () => import("./lit.ts");
  console.log((await load()) === (await load()), (await load()) === a);
  a.o.n = 5;
  console.log(b.o.n, Lit.o.n);
  const seen = new Set<unknown>([a, b, c]);
  console.log(seen.size);
}
await shared();

// An enum, a namespace, renamed exports, and other collections.
async function nested() {
  const m: any = await import("./m.ts");
  console.log(Object.keys(m).join());
  console.log(m.Kind.Two, m.Kind[1], m.deep.inside, m.plus(3), m.d.length, m.d === m.d, m.sizes.join());
  console.log(m.s.has(2), m.list.join("-"), m.default.z);
  const t = await import("./m.ts");
  t.list.push("r");
  m.list.push("s");
  console.log(t.list.join(), m.list.join(), t.list === m.list, t.d.length, t.Kind.One, t.deep.inside);
  const o: object = Plain;
  console.log(Object.keys(o).join(), JSON.stringify(Plain));
  const set = new Set<Promise<{ list: string[] }>>([import("./m.ts")]);
  for (const p of set) console.log((await p).list.length);
  const map = new Map<string, () => Promise<any>>([["m", () => import("./m.ts")]]);
  console.log((await map.get("m")!()).list.length);
  function over(x: string): Promise<number>;
  function over(x: Promise<any>): Promise<number>;
  async function over(x: any) { return typeof x === "string" ? 0 : (await x).list.length; }
  console.log(await over(import("./m.ts")));
  await Promise.resolve(import("./m.ts")).then((v) => console.log(v.list.length));
}
await nested();
