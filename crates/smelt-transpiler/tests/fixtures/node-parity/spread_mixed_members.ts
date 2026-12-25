// A spread's members of other types beside a function.
type Held = { readonly go: (x: number) => void; readonly idle: boolean; readonly n: number };
function make(): Held { return { go: (x) => { console.log("go", x); }, idle: true, n: 3 }; }
function wrap(k: number) { const inner = make(); return { ...inner, call: (x: number) => x + k }; }
const w = wrap(2); console.log(w.call(1), w.idle, w.n, typeof w.go); w.go(4);
const base = make(); const direct = { ...base, call: (x: number) => x }; console.log(direct.call(1), direct.idle, direct.n);
