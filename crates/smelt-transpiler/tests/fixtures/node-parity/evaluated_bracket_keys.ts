// Keys whose type is one name, or a few, but which are not constants: the key is evaluated,
// once, and then looked up.
interface Shape { size: number; tags: string[] }
const s: Shape = { size: 9, tags: ["x"] };
let seen = "";
function key(): "size" { seen += "k"; return "size"; }
console.log(s[key()], seen);
s[key()] = 10;
console.log(s.size, seen);
for (const name of ["size", "tags"] as const) console.log(name, s[name]);
