// An `any` name taken before the record is widened sees what the wider name writes.
const own: Record<string, string> = { a: "1" };
const loose: any = own;
const wide: Record<string, string | number> = own;
wide["n"] = 2;
console.log(loose["n"], loose.a, Object.keys(loose), JSON.stringify(loose), "n" in loose);
loose["m"] = 3;
delete loose["a"];
console.log(wide["m"], JSON.stringify(own), JSON.stringify(wide), Object.values(loose), loose);
const pick = (value: unknown): unknown => (value as Record<string, unknown>)["n"];
console.log(pick(own), pick(wide), pick(loose), { ...loose });
export {};
