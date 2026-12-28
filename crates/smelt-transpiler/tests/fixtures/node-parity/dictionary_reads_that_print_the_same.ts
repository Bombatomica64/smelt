/** Read at the dictionary's type, a value of another type converts where that prints what Node prints. */
type S = Record<string, string>; type N = Record<string, number>; type B = Record<string, boolean>;
const s: S = { a: "a" }, u: any = s; u.n = 5; u.t = true; u.f = 1.5; const key = "n" + "";
const { a, ...rest } = s; const { n = "none" } = s; const query = (p: S): string => Object.entries(p).map(([k, v]) => k + "=" + v).join("&");
console.log(`${s.n} ${s[key]} ${s.t} ${n}`, [s.n, s.f].join(), Object.values(s).join(), query(s), rest.n + a, ({ ...s }).n + "x"); let text = ""; for (const k in s) text += s[k]; for (const v of Object.values(s)) text += v; console.log(text);
// The dictionary keeps what was written.
console.log(s, JSON.stringify(s), JSON.stringify({ ...s }), u.n === 5, typeof u.n, u.t === true, u.n + 1); s.n = s.n + "1"; console.log(u.n, JSON.stringify(u)); u.n = 6; console.log(`${s.n}`, u);
const given: any = { a: "1", n: 5 }; console.log(query(given), given.n + 1, given); class Box { constructor(public d: S) {} } const box = new Box(given); given.m = 7; console.log(`${box.d.m}`, query(box.d), box);
// So do the lists and dictionaries inside it.
const lists: Record<string, string[]> = { a: ["a"] }, l: any = lists; l.b = [5, true, "x"]; console.log(lists.b.join("-"), Object.values(lists).map((one) => one.join()).join(";"), JSON.stringify(l), typeof l.b[0]);
const nested: Record<string, S> = { a: { q: "q" } }, m: any = nested; m.b = { n: 5, t: false }; nested.b.w = "w"; m.b.v = 6; console.log(`${nested.b.n} ${nested.b.t} ${nested.b.v}`, JSON.stringify(m), m);
// `null` is no more true than `false`, and `undefined` is a value of every list.
const flags: B = { a: true }, f: any = flags; f.b = null; f.c = undefined; console.log(flags.b ? "yes" : "no", !flags["b"], flags.c ? "yes" : "no", Object.values(flags).filter((v) => v).length, Object.entries(flags).filter(([, v]) => !v).map(([k]) => k), f, JSON.stringify(f)); if (flags.b) console.log("wrong");
const words: S = { a: "a" }, w: any = words; w.b = undefined; const sums: N = { a: 1 }, c: any = sums; c.b = undefined; console.log(words.b === undefined, sums.b === undefined, flags.c === undefined, Object.values(words).filter((v) => v), Object.entries(words).filter(([, v]) => v), Object.values(sums).filter((v) => v), Object.entries(sums).filter(([, v]) => v), Object.values(words).length, Object.values(sums).length, Object.values(flags).length);
export {};
