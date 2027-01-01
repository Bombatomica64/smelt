type Json = null | boolean | number | string | Json[] | { [key: string]: Json };
let nested: Json = [];
for (let i = 0; i < 200000; i++) nested = i % 2 === 0 ? [nested] : { at: nested };
let levels = 0;
let at: Json = nested;
while (at !== null && typeof at === "object") {
  const next: Json | undefined = Array.isArray(at) ? at[0] : at.at;
  if (next === undefined) break;
  at = next;
  levels += 1;
}
console.log(levels);
