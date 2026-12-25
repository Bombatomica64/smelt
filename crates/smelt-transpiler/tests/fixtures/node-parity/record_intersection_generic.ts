interface Box<T> { value: T }
type Tagged<T> = Box<T> & { tag: string };
function show<T>(t: Tagged<T>): string { const b: Box<T> = t; return `${t.tag}:${String(b.value)}`; }
const t: Tagged<number> = { value: 1, tag: "n" };
const bx: Box<number> = t; bx.value = 12;
console.log(show(t), t.value);
console.log(show({ value: "s", tag: "str" }));
type WithId<T> = T & { id: string };
interface User { name: string }
function withId<T extends object>(x: T, id: string): T & { id: string } { return { ...x, id }; }
const u = withId({ name: "Ann" }, "1"); console.log(u.name, u.id, JSON.stringify(u));
const v: WithId<User> = { name: "Bob", id: "2" };
const vu: User = v; vu.name = "Bobby"; console.log(v.name, v.id, JSON.stringify(v));
const w: WithId<User> = withId<User>({ name: "Cy" }, "3");
const wu: User = w; wu.name = "Cyrus"; console.log(w.name, w.id);
type PairOf<A, B> = Box<A> & { other: Box<B> };
const po: PairOf<number, string> = { value: 1, other: { value: "o" } };
const ot: Box<string> = po.other; ot.value += "k"; console.log(po.other.value, po.value);
function id<T extends User>(x: T & { id: string }): string { x.id += "?"; return x.name + x.id; }
const ub = { name: "D", id: "4" }; console.log(id(ub), ub.id);
