interface Ages { [name: string]: number }
const a: Ages = { bob: 1, amy: 2 };
a["zed"] = 3; a.kim = 4; delete a.bob;
console.log(Object.keys(a).join(), a.amy, a["zed"], "bob" in a, a["none"] === undefined);
let s = 0; for (const k in a) s += a[k]; console.log(s);
const alias = a; alias.amy += 10; console.log(a.amy, JSON.stringify(a));
