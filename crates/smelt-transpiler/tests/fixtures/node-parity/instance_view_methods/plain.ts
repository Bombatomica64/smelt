interface P { n: number; bump?(): void }
interface Q { n: number; bump(): void }
class C { n = 1; bump() { this.n++; } }
const c = new C(); const p: P = c; const q: Q = c;
p.n = 5; console.log(c.n, q.n); q.bump(); console.log(p.n);
export {};
