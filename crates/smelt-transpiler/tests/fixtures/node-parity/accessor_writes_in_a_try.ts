export {};
const store: Record<string, unknown> = {
  set s(v: unknown) { throw new Error("no " + String(v)); },
  get only(): number { return 1; },
};
const key: string = "s";
try { store.s = 4; console.log("not reached"); } catch (e) { console.log((e as Error).message); }
try { store[key] = 5; console.log("not reached"); } catch (e) { console.log((e as Error).message); }
try { store.only = 5; console.log("not reached"); } catch (e) { console.log((e as Error).constructor.name); }
const nums: Record<string, number> = { set s(v: number) { throw new RangeError("num " + v); }, b: 1 } as Record<string, number>;
try { nums.s = 6; console.log("not reached"); } catch (e) { console.log((e as Error).message); }
try { nums[key] = 7; console.log("not reached"); } catch (e) { console.log((e as Error).message); }
const erased: any = store;
try { erased.s = 8; console.log("not reached"); } catch (e) { console.log((e as Error).message); }
try { erased[key] = 9; console.log("not reached"); } catch (e) { console.log((e as Error).message); }
function put(r: Record<string, unknown>, v: number): string {
  try { r.s = v; return "stored"; } catch { return "caught"; } finally { console.log("finally"); }
}
console.log(put(store, 1), put({}, 2));
{
const nums: Record<string, number> = { set s(v: number) { throw new RangeError("num " + v); }, get g() { return 2; }, b: 1 };
nums.b = 3;
try { nums.s = 6; console.log("not reached"); } catch (e) { console.log((e as Error).message); }
try { nums.g = 6; console.log("not reached"); } catch (e) { console.log((e as Error).message, e instanceof TypeError); }
const store: Record<string, unknown> = { get only(): number { return 1; }, set s(v: unknown) { throw new Error("no " + String(v)); } };
try { store.only = 5; console.log("not reached"); } catch (e) { console.log((e as Error).message); }
class C { private n = 1; get v() { return this.n; } set v(x: number) { if (x < 0) throw new RangeError("neg " + x); this.n = x; } get only() { return 7; } }
const c = new C(); const a: any = c;
try { a.v = -1; console.log("not reached"); } catch (e) { console.log((e as Error).message); }
try { a.v = 4; console.log(c.v); } catch (e) { console.log((e as Error).message); }
try { a.only = 4; console.log("not reached"); } catch (e) { console.log((e as Error).message); }
try { Object.assign(store, { s: 3 }); console.log("not reached"); } catch (e) { console.log((e as Error).message); }
try { a.v += 1; a.v++; console.log(c.v); a.v -= 100; } catch (e) { console.log((e as Error).message); }
}
