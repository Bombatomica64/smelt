// the same accesses on objects that refuse writes
interface Conf { [k: string]: number | undefined; port: number }
const c: Conf = { port: 1, a: 2 }; c["b"] = 3; Object.freeze(c); const key: string = "a";
function tries(name: string, act: () => void): void { try { act(); console.log(name, "written"); } catch (e) { console.log(name, e instanceof TypeError); } }
tries("there", () => { c[key] = 9; }); tries("new", () => { c["z"] = 9; }); tries("named", () => { c.port = 9; }); tries("deleted", () => { delete c["a"]; });
console.log(JSON.stringify(c), c[key], Object.isFrozen(c));
const s: Conf = { port: 1, a: 2 }; Object.seal(s); s[key] = 5; s.port = 3; console.log(JSON.stringify(s), Object.isSealed(s), Object.isFrozen(s));
export {};
