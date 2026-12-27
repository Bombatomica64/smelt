function counts(...given: unknown[]): number { return given.length; }
type Say = (text: string, times?: number) => string | number;

// The key is only known when it runs, and the object is an `any`.
class Field { tell: Say = (text, times) => text + "/" + String(times); mark = 1; }
class Holder { constructor(public inner: Field) {} }
interface Marked { mark: number }
const held: Say[] = [counts];
const via = (field: Field): string | number => field.tell("a");
function put(object: any, key: string, value: unknown): void { object[key] = value; }
const one = new Field();
console.log(held[0]!("a"), via(one));
put(one, ["te", "ll"].join(""), counts);
console.log(via(one), one.tell.name, one.tell.length);
// Through another object, a list, and a view of the object that lacks the field.
const holder: any = { held: new Holder(new Field()) };
const inner: Field = holder.held.inner;
put(holder.held.inner, "tell", counts);
console.log(via(inner));
const many = [new Field(), new Field()];
(many as any[]).forEach((object) => { object[["t", "ell"].join("")] = counts; });
console.log(many.map(via).join());
const seen: Marked = new Field();
put(seen, "tell", counts);
console.log(via(seen as Field));
export {};
