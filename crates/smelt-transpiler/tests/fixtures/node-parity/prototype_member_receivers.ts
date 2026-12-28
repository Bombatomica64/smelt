// Members added to a built-in's prototype whose `this` is declared at every kind
// of type, with and without parameters of their own.
(Array.prototype as any).count = function (this: unknown[]) { return this.length; };
(Array.prototype as any).countAny = function (this: any) { return this.length; };
(Array.prototype as any).countNum = function (this: number[]) { return this.length; };
(Array.prototype as any).firstOf = function (this: unknown[], n: number) { return this.slice(0, n); };
(String.prototype as any).twice = function (this: unknown) { return String(this) + String(this); };
(Array.prototype as any).pushed = function (this: unknown[], x: unknown) { this.push(x); return this.length; };
(Array.prototype as any).rest = function (this: unknown[], ...xs: unknown[]) { return `${this.length} ${xs.length}`; };
const a = [1, 2, 3];
console.log((a as any).count(), (a as any).countAny(), (a as any).countNum());
console.log((a as any).firstOf(2), (a as any).pushed(9), a.length);
console.log((a as any).rest(1, 2), (a as any).rest());
console.log(("ab" as any).twice());
const box: any = [1, 2, 3];
box.own = function (this: unknown[]) { return this.length; };
console.log(box.own());
(Map.prototype as any).total = function (this: Map<unknown, unknown>) { return this.size; };
console.log((new Map([[1, 2], [3, 4]]) as any).total());
(Array.prototype as any).toJSON = function (this: unknown[]) { return `list of ${this.length}`; };
console.log(JSON.stringify({ a }));

// `JSON.stringify` asks only objects and bigints for a `toJSON`.
delete (Array.prototype as any).toJSON;
(String.prototype as any).toJSON = function () { return "text"; };
const mixed: any = [null, undefined, 1, "s", true];
console.log(JSON.stringify("s"), JSON.stringify(mixed));
(Object.prototype as any).toJSON = function () { return "object"; };
console.log(JSON.stringify("s"), JSON.stringify(1), JSON.stringify(null as any), JSON.stringify(mixed));
