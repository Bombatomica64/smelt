// An object literal seen at a type with an optional property more is one object
// under both names, also for the property its first type leaves out.
export {};
interface Versioned { version: number }
interface Tagged { version: number; tag?: string }
const plain: Versioned = { version: 3 };
const seen: Tagged = plain;
console.log(seen.tag, "tag" in seen, Object.keys(plain).length);
seen.tag = "x";
plain.version = 4;
console.log(seen.version, seen.tag, Object.keys(plain).length);
seen.version = 5;
console.log(plain.version, JSON.stringify(plain), plain === seen);
