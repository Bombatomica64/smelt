// `T | null` at a `T` that is `X | undefined`: `null` is of the parameter, `undefined` of the value,
// and the object of the caller is written.
class Box<T> { value: T; constructor(value: T) { this.value = value; } }
function field<T>(v: T | null, box: Box<T>): string { if (v === null) { return "null"; } box.value = v; return v === undefined ? "undefined" : "value"; }
function force<T>(v: T | null, box: Box<T>): void { box.value = v!; }
const c = new Box<string | undefined>("x");
const u = ["a"].find((s) => s === "b"); const w = ["a"].find((s) => s === "a");
const nu = JSON.parse("null") as string | null; const three: string | null | undefined = nu ?? u; const nul: string | null | undefined = nu;
console.log(field<string | undefined>("y", c), c.value, field<string | undefined>(null, c), c.value, field<string | undefined>(undefined, c), c.value);
console.log(field<string | undefined>(w, c), c.value, field<string | undefined>(u, c), c.value, field<string | undefined>(nu, c));
console.log(field<string | undefined>(three, c), field<string | undefined>(nul, c));
force<string | undefined>("z", c); console.log(c.value); force<string | undefined>(u, c); console.log(c.value);
const d = new Box<number[] | undefined>([1]); const list = [2]; console.log(field<number[] | undefined>(list, d), d.value === list);
export {};
