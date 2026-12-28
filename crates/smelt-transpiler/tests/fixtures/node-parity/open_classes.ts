class Store { [k: string]: number | (() => number); size = 0; sum() { let s = 0; for (const k of Object.keys(this)) { const v = this[k]; if (typeof v === "number") s += v; } return s; } }
const s = new Store(); s["a"] = 2; s.b = 3; s.size = 1; console.log(s.sum(), s.a, Object.keys(s).join()); const k: string = "size"; s[k] = 10; console.log(s.size);
class Named<T> { [k: number]: T; n = 1 } const c = new Named<string>(); c[0] = "z"; c[5] = "y"; console.log(c[0], c[5], Object.keys(c).join());
