(Object.prototype as any).toJSON = function () { return "from Object"; };
const held: any = [null, undefined, 1, "a", true];
console.log(JSON.stringify(null), JSON.stringify(1), JSON.stringify("a"), JSON.stringify({ a: null }), JSON.stringify(held));
delete (Object.prototype as any).toJSON;
(Array.prototype as any).toJSON = function (this: unknown[]) { return this.length; };
console.log(JSON.stringify(held), JSON.stringify({ a: [null], b: null }), Object.getOwnPropertyNames(held), Object.hasOwn(held, "length"));
export {};
