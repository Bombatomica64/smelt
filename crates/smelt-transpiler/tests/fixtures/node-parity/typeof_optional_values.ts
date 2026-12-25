// `typeof` of a value that may be missing, in a program that erases nothing.
class P { name = "x"; }
interface Q { size: number }
type F = () => string;
enum Side { Left = "left", Right = "right" }
function ofClass(p: P | undefined): string { return typeof p; }
function ofShape(q?: Q): string { return typeof q; }
function ofFunction(f: F | undefined): string { return typeof f; }
function ofNull(p: P | null): string { return typeof p; }
function ofSide(s: Side | undefined): string { return typeof s; }
function ofDate(d?: Date): string { return typeof d; }
class Holder { held?: P; back: F | null = null; }
const people: P[] = [new P()];
const shapes: Q[] = [];
const calls: F[] = [() => "called"];
const byName = new Map<string, P>([["a", new P()]]);
console.log("class", ofClass(new P()), ofClass(undefined));
console.log("shape", ofShape({ size: 1 }), ofShape());
console.log("function", ofFunction(() => "f"), ofFunction(undefined));
console.log("null", ofNull(new P()), ofNull(null));
console.log("enum", ofSide(Side.Left), ofSide(undefined));
console.log("date", ofDate(new Date(0)), ofDate());
console.log("elements", typeof people[0], typeof people[9], typeof shapes[0], typeof calls[0], typeof calls[9]);
console.log("asserted", typeof people[0]!, typeof people[9]!, typeof calls[9]!);
console.log("lookups", typeof byName.get("a"), typeof byName.get("z"), typeof people.find((p) => p.name === "none"));
const holder = new Holder();
console.log("fields", typeof holder.held, typeof holder.back);
holder.held = new P(); holder.back = () => "back";
console.log("fields set", typeof holder.held, typeof holder.back);
