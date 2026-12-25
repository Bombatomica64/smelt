// What a call binds before it answers runs after the operands before the call.
let step = 1;
const bump = () => { step += 10; return step; };
const three = (a: number, b: number, c: number) => `${a}|${b}|${c}`;
const pairOf = (): [number, number] => [bump(), bump()];
const listOf = () => [bump(), bump()];
console.log(three(step, ...pairOf()), step);
const [p, q, r] = [step, ...listOf()]; console.log(p, q, r);
const rest = (...xs: number[]) => xs.join();
console.log(rest(step, ...listOf(), step));
const target: { a: number; b?: number } = { a: 1 };
console.log(target.b, Object.assign(target, { b: bump() }).b, step);
console.log(step, Object.freeze({ s: bump() }).s, step);
const opt = (n: number): { v: number } | undefined => (n > 0 ? { v: bump() } : undefined);
console.log(step, opt(1)?.v, step, opt(0)?.v ?? bump(), step);
console.log(step, step ? step++ : 0, step);
console.log(step, step > 0 && step++, step);
class C { static n = 1; static #p = 1; static run() { return [C.#p, C.#p++, C.#p].join(); } }
console.log(C.n, C.n++, C.n, C.run());
class D extends C {}
console.log(D.n, C.n++, D.n);
const f = three.bind(null, step, step++); console.log(f(step), step);
let s2 = "a"; const w = () => (s2 += "!");
console.log(`${s2}${w()}${s2}`, s2 + w() + s2, { s: s2, t: w(), u: s2 });
let xs = [1]; const put = () => { xs = [...xs, 0]; };
console.log(xs, (xs = [9]), xs); put(); console.log(xs.length, xs[0]++, xs);
let i = 0; const next = () => i++;
const arr = [10, 20, 30, 40];
arr[i++] = i; arr[i] = i++; console.log(arr, i, arr[i++], arr[i], next(), i);
let k = 0; const kk = () => k;
for (let z = k++; z < 3; z = k++) console.log(z, k, kk());
while (k++ < 6) console.log(k);
switch (k++) { case 7: console.log("seven", k); break; default: console.log(k); }
const later = async () => { console.log(k, k++, await Promise.resolve(k), k); }; later();
