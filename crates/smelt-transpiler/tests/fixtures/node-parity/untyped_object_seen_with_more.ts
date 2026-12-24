// An object that code without a type made or changed, read as a record and seen as
// another one with a property more, is one object, and keeps what it holds there.
// Every use has its own record types and its own program part.
function parameter(): void {
  interface Bare1 { a: number }
  interface View1 { a: number; b?: string }
  function see(v: any): View1 { const s: Bare1 = v; const t: View1 = s; t.a = 7; return t; }
  const o: any = { a: 1, b: "p" };
  const t = see(o);
  t.b = "q";
  console.log("parameter", o.a, o.b, t.b, JSON.stringify(t), Object.keys(t).join());
}

function parsed(): void {
  interface Bare2 { a: number }
  interface View2 { a: number; b?: string }
  const s: Bare2 = JSON.parse('{"a":1,"b":"j"}');
  const t: View2 = s;
  t.a = 2;
  s.a += 1;
  console.log("parsed", s.a, t.a, t.b, JSON.stringify(s), Object.keys(s).join(), Object.keys(t).join());
}

function listed(): void {
  interface Bare3 { a: number }
  interface View3 { a: number; b?: string }
  const l: any[] = [{ a: 1, b: "l" }];
  const s: Bare3 = l[0];
  const t: View3 = s;
  t.a = 2;
  console.log("listed", l[0].a, t.b);
}

function frozen(): void {
  interface Bare4 { a: number }
  interface View4 { a: number; b?: string }
  const o: any = Object.freeze({ a: 1, b: "f" });
  const s: Bare4 = o;
  const t: View4 = s;
  try { t.a = 2; console.log("no throw"); } catch (e) { console.log("frozen", e instanceof TypeError); }
  try { t.b = "g"; console.log("no throw"); } catch (e) { console.log("frozen", e instanceof TypeError); }
  console.log("frozen", s.a, t.b);
}

function late(): void {
  interface Bare5 { a: number }
  interface View5 { a: number; b?: string }
  const o: any = { a: 1 };
  const s: Bare5 = o;
  const t: View5 = s;
  o.b = "late";
  console.log("late", t.b, "b" in t, Object.keys(s).join());
  delete o.b;
  console.log("late", t.b, "b" in t, Object.keys(s).join());
}

function wrongType(): void {
  interface Bare6 { a: number }
  interface View6 { a: number; b?: string }
  const o: any = { a: 1, b: "x" };
  const s: Bare6 = o;
  const t: View6 = s;
  o.a = "bad";
  console.log("wrong type", JSON.stringify(t), JSON.stringify(s), t.b);
}

function anyUse(): void {
  interface Bare7 { a: number }
  interface View7 { a: number; b?: string }
  const s: Bare7 = JSON.parse('{"a":1,"b":5}');
  const t: View7 = s;
  const u: unknown = t.b;
  console.log("any use", u, String(t.b), `<${t.b}>`, typeof t.b, t.b === undefined, t.b);
  console.log("any use", JSON.stringify(t), JSON.stringify({ ...t }), Object.keys(t).join());
}

function narrowUse(): void {
  interface Bare8 { a: number }
  interface View8 { a: number; b?: string }
  const s: Bare8 = JSON.parse('{"a":1,"b":5}');
  const t: View8 = s;
  try {
    console.log("narrow use", t.b ? t.b.toUpperCase() : "none");
  } catch (e) {
    console.log("narrow use", e instanceof TypeError);
  }
  t.b = "text";
  console.log("narrow use", t.b.toUpperCase(), JSON.stringify(s));
}

function filled(): void {
  interface Bare9 { a: number }
  interface View9 { a: number; b?: string }
  function fill(value: any): void { value.b = 5; }
  const s: Bare9 = { a: 1 };
  const t: View9 = s;
  fill(s);
  console.log("filled", String(t.b), JSON.stringify(t), t === s);
}

parameter();
parsed();
listed();
frozen();
late();
wrongType();
anyUse();
narrowUse();
filled();

export {};
