interface P { m: Set<string>; l: string }
const p: P = { m: new Set(), l: "a" }; p.m.add("x"); console.log(p.m.size);
