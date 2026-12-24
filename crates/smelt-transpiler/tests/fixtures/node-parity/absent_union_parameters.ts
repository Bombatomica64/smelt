// `null` and `undefined` reaching a parameter typed as a union with an object
// among its arms: a test of the parameter answers as in JavaScript, and the
// first use of it as an object throws.
import { measure } from "./surface.ts";

interface A { kind: "a"; secure: true }
interface B { kind: "b"; secure: boolean; n: number }
class Point { x = 1; secure = false; }
const none: any = JSON.parse("null");
const nothing: any = ({} as any).missing;
const message = (e: unknown): string => "caught " + (e as Error).message;

function part(p: A | B): string {
  try { return String(p.secure); } catch (e) { return message(e); }
}
function inPlace(p: { a: number } | { b: string; a: number }): string {
  try { return String(p.a); } catch (e) { return message(e); }
}
function mixed(p: A | Point): string {
  try { return String(p.secure); } catch (e) { return message(e); }
}
function optional(p?: A | B): string {
  try { return String(p!.secure); } catch (e) { return message(e); }
}
function nullable(p: A | B | null): string {
  if (p === null) return "null";
  return String(p.secure);
}
function narrowed(p: A | B): string {
  try {
    if (p.kind === "a") return "a " + p.secure;
    return "b " + p.n;
  } catch (e) { return message(e); }
}
function switched(p: A | B): string {
  try {
    switch (p.kind) {
      case "a": return "a " + p.secure;
      case "b": return "b " + p.n;
    }
  } catch (e) { return message(e); }
}
function byIn(p: A | B): string {
  try { return "n" in p ? "b " + p.n : "a " + p.secure; } catch (e) { return (e as Error).name; }
}
function byClass(p: A | Point): string {
  try { return p instanceof Point ? "point " + p.x : "a " + p.secure; } catch (e) { return message(e); }
}
function tested(p: A | B): string {
  if (!p) return "none";
  return p.kind;
}
function destructured({ kind }: A | B): string { return kind; }
class Holder {
  text: string;
  constructor(p: A | B) {
    try { this.text = p.kind; } catch (e) { this.text = message(e); }
  }
  read(p: A | B): string {
    try { return p.kind + this.text; } catch (e) { return message(e); }
  }
}
const arrow = (p: A | B): string => {
  try { return p.kind; } catch (e) { return message(e); }
};
function passedOn(p: A | B): string { return part(p) + "/" + narrowed(p); }
function printed(p: A | B): void { console.log(p, typeof p); }
// Two absences the source declares.
function declared(p: A | Point | null | undefined): string {
  return p instanceof Point ? "point " + p.x : "other " + p?.secure;
}
// `?.` and `??` on a parameter that declares no absence.
function chained(p: A | Point): string {
  return p?.secure + " " + (p ?? new Point()).secure;
}
// `??` gives the argument itself, so a write to it reaches the caller.
function moved(p: A | Point): void {
  const q = p ?? new Point();
  if (q instanceof Point) q.x = 5;
}
class Reader {
  read(p: A | B): string {
    return p.kind;
  }
}
class Loud extends Reader {
  override read(p: A | B): string {
    return p.kind + "!";
  }
}
function through(reader: Reader, p: any): string {
  try { return reader.read(p); } catch (e) { return message(e); }
}

// A union with an arm that is no object.
function text(p: A | string): string {
  try { return typeof p === "string" ? "s " + p.length : "o " + p.secure; } catch (e) { return message(e); }
}
function either(p: A | string): string {
  if (typeof p === "object") return "object";
  return "other " + typeof p;
}
function truthy(p: A | number): string { return p ? "some" : "none"; }
function compared(p: A | string): string { return p === "x" ? "x" : "not x"; }
function listed(p: A | string[]): string {
  try { return Array.isArray(p) ? "list " + p.length : "o " + p.secure; } catch (e) { return message(e); }
}

// Only checked values reach these, or only `null` does.
function onlyChecked(p: A | B): string { return p.kind; }
function onlyNull(p: A | B): string {
  try { return p.kind; } catch (e) { return message(e); }
}

const a: A = { kind: "a", secure: true };
const b: B = { kind: "b", secure: false, n: 3 };
for (const value of [none, nothing]) {
  console.log("part", part(value));
  console.log("inPlace", inPlace(value));
  console.log("mixed", mixed(value));
  console.log("optional", optional(value));
  console.log("narrowed", narrowed(value));
  console.log("switched", switched(value));
  console.log("byIn", byIn(value));
  console.log("byClass", byClass(value));
  console.log("tested", tested(value));
  try { console.log(destructured(value)); } catch (e) { console.log("destructured", (e as Error).name); }
  console.log("constructor", new Holder(value).text);
  console.log("method", new Holder(b).read(value));
  console.log("arrow", arrow(value));
  console.log("passedOn", passedOn(value));
  printed(value);
  console.log("override", through(new Loud(), value), through(new Reader(), value));
  try { console.log(measure(value)); } catch (e) { console.log("measure", message(e)); }
  console.log("text", text(value), either(value), truthy(value), compared(value), listed(value));
}
console.log("nullable", nullable(none), nullable(a));
console.log(part(a), narrowed(a), narrowed(b), switched(b), byIn(b), byIn(a), byClass(new Point()), byClass(a), tested(b));
console.log(inPlace({ a: 1 }), mixed(new Point()), optional(b), destructured(a), new Holder(a).read(b), arrow(b), passedOn(b));
printed(b);
console.log(declared(new Point()), declared(null), declared(undefined), declared(a));
console.log(chained(none), chained(nothing), chained(a), chained(new Point()));
const corner = new Point();
moved(corner); moved(none); moved(nothing);
console.log(corner.x);
console.log(through(new Loud(), a), measure({ shape: "circle", radius: 2 }), measure({ shape: "square", side: 4 }));
console.log(text("ab"), text(a), either("s"), either(a), truthy(0), truthy(7), compared("x"), listed(["q"]), listed(a));
console.log(onlyChecked(b), onlyNull(null as any), onlyNull(a));
