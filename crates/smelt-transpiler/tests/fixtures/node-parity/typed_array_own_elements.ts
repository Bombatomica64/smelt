/** A typed array owns a property for each element, and no other. */
const u = new Uint8Array(2), f = new Float64Array(1), b = Buffer.from("ab"), i = 1, k: string = "0", far = 5;
console.log(Object.hasOwn(u, "0"), Object.hasOwn(u, "2"), Object.hasOwn(u, i), Object.hasOwn(u, far), Object.hasOwn(u, k), Object.hasOwn(u, "length"), Object.hasOwn(u, "x"));
console.log(u.hasOwnProperty(1), u.hasOwnProperty("5"), Object.prototype.hasOwnProperty.call(u, "0"), Object.hasOwn(b, 1), Object.hasOwn(b, 2), Object.hasOwn(f, "0"));
console.log("0" in u, "2" in u, 1 in u, i in u, k in u, far in u, "length" in u, "x" in u, "set" in u, 0 in f, 1 in f, "1" in b, "2" in b);
function has(bytes: Uint8Array | undefined, at: number): boolean { return bytes !== undefined && at in bytes; }
console.log(has(u, 1), has(u, 2), has(undefined, 0));
const table: Record<string, number> = { "1": 5 }; console.log(Object.hasOwn(table, 1), Object.hasOwn(table, 2), Object.hasOwn({ 7: "a" } as object, 7));
export {};
