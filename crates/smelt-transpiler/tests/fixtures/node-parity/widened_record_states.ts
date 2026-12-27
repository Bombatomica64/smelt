// A frozen or sealed record, one with a prototype and one with a symbol key stay so when widened.
type Wide = Record<string, number | string>;
const frozen: Record<string, number> = { a: 1 };
Object.freeze(frozen);
const wide: Wide = frozen;
try { wide["b"] = "x"; console.log("written"); } catch (error) { console.log(error instanceof TypeError); }
console.log(Object.isFrozen(wide), Object.isFrozen(frozen), JSON.stringify(frozen));
const later: Record<string, number> = { a: 1 };
const laterWide: Wide = later;
laterWide["s"] = "s";
Object.freeze(later);
try { laterWide["b"] = "x"; console.log("written"); } catch (error) { console.log(error instanceof TypeError); }
console.log(Object.isFrozen(laterWide), JSON.stringify(later));
const tag = Symbol("tag");
const keyed: Record<PropertyKey, number> = { a: 1, [tag]: 2 };
const keyedWide: Record<PropertyKey, number | string> = keyed;
keyedWide["b"] = "b";
console.log(keyed[tag], keyedWide[tag], Object.keys(keyed), Object.getOwnPropertySymbols(keyedWide).length);
export {};
