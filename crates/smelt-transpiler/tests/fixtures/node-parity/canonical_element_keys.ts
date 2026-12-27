/** Only the plain text of an index names an element. */
const xs = [1, 2], a: any = xs, u = new Uint8Array(2), e: any = u, s: any = "ab", b = Buffer.from("ab"), d: any = new Headers(), o: any = { equals: 1 };
const keys: string[] = ["0", "01", "1.0", " 1", "+1", "-0", "", "2", "1"];
const show = (has: (key: string) => boolean): void => console.log(keys.filter(has).join());
show((k) => k in xs); show((k) => k in a); show((k) => k in u); show((k) => k in e); show((k) => k in b); show((k) => k in Object("ab"));
show((k) => Object.hasOwn(xs, k)); show((k) => Object.hasOwn(a, k)); show((k) => Object.hasOwn(u, k)); show((k) => Object.hasOwn(e, k));
show((k) => a[k] !== undefined); show((k) => e[k] !== undefined); show((k) => s[k] !== undefined);
console.log("01" in u, "1.5" in u, "-1" in u, "" in u, "1" in u);
a["01"] = 9; console.log(xs.length, a["01"], a[1], Object.keys(a));
console.log("readUInt8" in b, "equals" in b, "write" in b, "toString" in b, "byteLength" in b, "nope" in b, "readUInt8" in u, "constructor" in u);
console.log("append" in d, "getSetCookie" in d, "equals" in d, "set" in e, "append" in e, "equals" in o, "append" in o);
for (const k in u) console.log(k, typeof k);
for (const k in e) console.log(k);
const some: Uint8Array | undefined = u; for (const k in some) console.log(k);
for (const k in new Float64Array(0)) console.log(k);
export {};
