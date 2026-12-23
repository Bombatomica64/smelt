// A value of one union in a slot of another: the arm it enters is the one
// TypeScript assigns it to.

// Both target arms have the same fields: only `unit` decides. The target lists
// them in the other order.
interface Px { unit: "px"; size: number; label?: string }
interface Em { unit: "em"; size: number; label?: string }
interface PlainPx { unit: "px"; size: number }
interface PlainEm { unit: "em"; size: number }
const show = (length: Px | Em): string =>
  length.unit === "px"
    ? `${length.size}px${length.label ?? ""}`
    : `${length.size}em${length.label ?? ""}`;
const showPlain = (length: PlainEm | PlainPx): string => show(length);
console.log(showPlain({ unit: "px", size: 1 }), showPlain({ unit: "em", size: 2 }));

// One object alone in the slot of a union.
const px: PlainPx = { unit: "px", size: 3 };
const em: PlainEm = { unit: "em", size: 4 };
console.log(show(px), show(em));

// The optional field is absent, and stays absent.
type Short = { k: "n"; v: number } | { k: "s"; w: string };
type Long = { k: "n"; v: number } | { k: "s"; w: string; extra?: number };
const long = (value: Long): string =>
  value.k === "n"
    ? `n${value.v}`
    : `s${value.w} ${value.extra ?? "-"} ${"extra" in value} ${JSON.stringify(value)}`;
const short = (value: Short): string => long(value);
console.log(short({ k: "n", v: 1 }), short({ k: "s", w: "q" }));

// No discriminant: the arm with most of the fields.
interface Base { id: number }
interface Named { id: number; name: string }
interface Tagged { id: number; name: string; tag?: string }
const naming = (value: Base | Tagged): string =>
  "name" in value ? value.name + (value.tag ?? "!") : `#${value.id}`;
const named = (value: Base | Named): string => naming(value);
const two: Named = { id: 2, name: "two" };
console.log(named({ id: 3 }), named(two));

// Every arm in a slot of one type.
const id = (value: Base): number => value.id;
const anyId = (value: Base | Named): number => id(value);
const other = (value: Named | Tagged): number => id(value);
console.log(anyId({ id: 1 }), anyId(two), other(two));

// One type whose discriminant names several arms: the value it holds decides.
interface On { on: true; level: number }
interface Off { on: false; level: number }
interface Switch { on: boolean; level: number }
const state = (value: On | Off | string): string =>
  typeof value === "string" ? value : value.on ? `on${value.level}` : `off${value.level}`;
const read = (value: Switch | string): string => state(value);
console.log(read({ on: true, level: 1 }), read({ on: false, level: 2 }), read("none"));

interface Half { code: 1 | 2; at: string }
interface One { code: 1; at: string; first?: boolean }
interface Two { code: 2; at: string; second?: boolean }
const step = (value: One | Two | number): string =>
  typeof value === "number" ? `${value}` : value.code === 1 ? `one ${value.at}` : `two ${value.at}`;
const half = (value: Half | number): string => step(value);
console.log(half({ code: 2, at: "b" }), half({ code: 1, at: "a" }), half(7));

// Arms that hold such objects.
const count = (value: number | Px[] | Em): string =>
  typeof value === "number" ? "n" : Array.isArray(value) ? value.map(show).join() : show(value);
const countPlain = (value: number | PlainPx[] | PlainEm): string => count(value);
console.log(countPlain(1), countPlain([px, px]), countPlain(em));
const call = (value: string | ((size: number) => Px)): string =>
  typeof value === "string" ? value : show(value(5));
const callPlain = (value: string | ((size: number) => PlainPx)): string => call(value);
console.log(callPlain((size) => ({ unit: "px", size })), callPlain("w"));

// A discriminant one level down.
interface InPx { size: PlainPx; note: string }
interface InEm { size: PlainEm; note: string }
interface OutPx { size: PlainPx; note: string; more?: number }
interface OutEm { size: PlainEm; note: string; more?: number }
const nested = (value: OutEm | OutPx): string => `${show(value.size)} ${value.note}`;
const nestedPlain = (value: InPx | InEm): string => nested(value);
const inPx: InPx = { size: px, note: "p" };
const inEm: InEm = { size: em, note: "e" };
console.log(nestedPlain(inPx), nestedPlain(inEm));

// Narrowed: the arm the check rules out never arrives.
const narrowed = (value: PlainPx | PlainEm | string): string => {
  if (typeof value === "string") return value;
  if (value.unit === "em") return "em only";
  const only: Px = value;
  return show(only);
};
console.log(narrowed(px), narrowed(em), narrowed("text"));
