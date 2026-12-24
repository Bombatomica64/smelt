class P { id = 1; next: P | null = null; name() { return `p${this.id}`; } }
interface Wide { id: number; next: Wide | null; name(): string; }
interface G<T> { v: T; next: G<T> | null; }
interface Get { id: number; next: Get | null; }
class K { n = 4; next: Get | null = null; get id() { return this.n; } set id(v: number) { this.n = v; } }
function cls(): string { const a: any = { id: 5 }; a.next = a; const p = a as P; return `${p.next!.next!.id}`; }
function gen(): string { const a: any = { v: 5 }; a.next = a; const p = a as G<number>; return `${p.next!.next!.v}`; }
function getter(): string { const k = new K(); k.next = k; const a: any = { id: 6 }; a.next = a; const p = a as Get; return `${p.next!.next!.id} ${(k as Get).next!.id}`; }
function wide(): string { const a: any = { id: 7, name: () => "w" }; a.next = a; const p = a as Wide; return `${p.next!.next!.id} ${p.next!.name()}`; }
for (const f of [cls, gen, getter, wide]) console.log(f());
