interface Link<T> { value: T; next: Link<T> | null; }
function sum(l: Link<number>, n: number): number { let s = 0; let c: Link<number> | null = l; for (let i = 0; i < n && c; i++) { s += c.value; c = c.next; } return s; }
const r: any = { value: 3 }; r.next = { value: 4, next: r };
console.log(sum(r as Link<number>, 5));
function cast<T>(v: unknown): T { return v as T; }
const q = cast<Link<number>>(r); console.log(sum(q, 3), q.next!.next === q);
class Node0 { constructor(public id: number, public kids: Node0[] = []) {} total(d: number): number { return d === 0 ? this.id : this.id + this.kids.reduce((s, k) => s + k.total(d - 1), 0); } }
const raw: any = { id: 2 }; raw.kids = [raw, raw]; const list: any = [raw];
const items = list as { id: number; kids: { id: number }[] }[]; console.log(items[0].kids[1].id);
const real = new Node0(1); real.kids.push(real); const back = (real as any) as Node0; console.log(back === real, back.total(3));
