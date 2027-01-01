export {};
function tried(act: () => boolean): void {
  try { console.log(act()); } catch (error) { console.log(error instanceof TypeError, (error as Error).message); }
}
const s: any = new String("ab"); const xs: any = [1, 2]; const o: any = { a: 1 };
tried(() => delete s[0]); tried(() => delete s.length); tried(() => delete s[5]); tried(() => delete s.other);
tried(() => delete xs.length); tried(() => delete xs[0]); tried(() => delete xs[9]); console.log(xs.length, xs[1]);
tried(() => delete o.a); tried(() => delete o.b); console.log(o);
tried(() => Reflect.deleteProperty(s, 0)); tried(() => Reflect.deleteProperty(xs, "length")); tried(() => Reflect.deleteProperty(xs, 1));
const p: any = new Proxy({ k: 1 } as Record<string, number>, { deleteProperty: (t, k) => k === "k" && delete t[k as string] });
tried(() => delete p.z); tried(() => Reflect.deleteProperty(p, "z")); tried(() => delete p.k);
const word: any = new String("cd"); let caught = "nothing";
try { delete word[0]; } catch (error) { caught = (error as Error).name; }
console.log(caught, word.length);
