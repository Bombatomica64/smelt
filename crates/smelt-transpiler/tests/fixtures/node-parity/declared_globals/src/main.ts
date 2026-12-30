import { count, install, label, reset } from "./state.ts";

declare global {
  var visits: number;
  var last: string | undefined;
}

console.log(typeof visits, "visits" in globalThis, typeof settings === "undefined");
install();
console.log(typeof visits, "visits" in globalThis, typeof settings === "undefined");

visits = 1;
visits += 2;
visits++;
console.log(visits, visits++, --visits, globalThis.visits, count());
last ??= "first";
last ??= "second";
last &&= `${last}!`;
console.log(last, label());
[visits, last] = [10, "pair"];
({ visits, renamed: last = "default" } = { visits: visits + 1 } as { visits: number; renamed?: string });
console.log(visits, last, count());
for (visits of [4, 5]) label();
for (visits = 0; visits < 3; visits++) label();
console.log(visits, (visits = 9) + 1, count());

function shadowed(visits: number): number {
  visits += 100;
  return visits;
}
console.log(shadowed(1), visits);
{
  let last = "inner";
  last += "!";
  console.log(last, label());
}

settings.retries += 1;
settings.tags.push("late");
console.log(settings.name, settings.retries, settings.tags.length, settings.tags.join());
settings = { name: "new", retries: 0, tags: [] };
console.log(settings.name, settings.tags.length, announce("done"));
total = settings.retries + 2;
console.log(total * 2);
reset();
console.log(visits, last, typeof last);
