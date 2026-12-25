// A write through an assertion changes the tuple under it.
const p: [number, number] = [1, 2];
const q = p;
delete (p as number[])[1];
console.log(q[1], q.length);
const r: [number, number] = [1, 2];
const s = r;
(r as number[])[1] = 5;
console.log(s[1]);
const t: [number, number] = [1, 2];
const u = t;
(t as number[]).push(5);
console.log(u.length);
const v: [number, number] = [1, 2];
const w = v;
(<number[]>v)[0]++;
console.log(w[0]);
