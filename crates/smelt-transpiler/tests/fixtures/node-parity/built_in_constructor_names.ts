const counts = new Map([["a", 1]]);
const held = [Map, URL, Date];
const Kind = Set;
console.log(counts instanceof Map, Map.name, URL.name, Error.name, Kind.name, held.map((h) => h.name), `${Date.name}!`);
