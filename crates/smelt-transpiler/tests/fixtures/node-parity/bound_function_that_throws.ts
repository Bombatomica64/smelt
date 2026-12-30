// A function on a receiver throws what the function throws.
class Box { constructor(public n: number) {} }
const box = new Box(1);
const fails = function (this: Box): number { if (this.n > 0) throw new Error(`fails ${this.n}`); return 1; };
try { fails.call(box); } catch (e) { console.log((e as Error).message); }
console.log(fails.call(new Box(0)));
const never = function (this: Box): never { throw new Error(`never ${this.n}`); };
try { never.call(box); } catch (e) { console.log((e as Error).message); }
const loose = function (this: any): number { if (this.n > 0) throw new Error(`loose ${this.n}`); return 2; };
try { loose.call(box); } catch (e) { console.log((e as Error).message); }
console.log(loose.call(new Box(0)));
export {};
