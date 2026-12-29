export {};
const s: any = Object("ab");
console.log("0" in s, typeof s, "length" in s);
const w: any = new String("cd"); console.log("1" in w, typeof w);
const n = Object(5); console.log("x" in n, typeof n);
console.log("0" in Object("ab"));
function show(f: (k: any) => boolean): void { console.log(["0", "2"].map(f)); }
show((k) => k in Object("ab"));
const t: any = Object("abc");
console.log(t.length, t[1], t + "d", t == "abc", t === "abc", t.toUpperCase(), JSON.stringify(t), t instanceof String, Object.keys(t), `${t}`, String(t), [...t]);
for (const c of t) console.log(c);
console.log(t.slice(1), Object.prototype.toString.call(t), t.valueOf() === "abc");
const u: any = new String("xyz");
console.log(Object.keys(u), u.slice(-2), u.indexOf("y"), u.includes("z"), u.concat("!"), u.at(-1), u.charAt(0), u.split(""), u.trim(), u.replace("x", "_"), Object.entries(u));
for (const key in t) console.log(key);
console.log(Object.keys(Object(5)), [...u].length, typeof Object("a"), Object(t) === t, new Set(u).size, Array.from(u));
const tagged: any = Object.assign(new String("hi"), { escaped: true });
console.log(Object.keys(tagged), Object.entries(tagged), tagged.escaped, `${tagged}`);
