import { find, partition } from "./list.ts";

const isText = (value: string | number): value is string => typeof value === "string";

const mixed: (string | number)[] = ["a", 1, "bc", 2, 3];
const [texts, rest] = partition(mixed, isText);
console.log(texts.join("+"), texts.length, rest.length, typeof texts[0]);

const [small, big] = partition([4, 9, 1, 7], (n) => n < 5);
console.log(small.join(","), big.join(","));

const word = find(mixed, isText);
console.log(word, word?.length);
console.log(find([3, 8, 12], (n) => n > 5), find([3], (n) => n > 5));
