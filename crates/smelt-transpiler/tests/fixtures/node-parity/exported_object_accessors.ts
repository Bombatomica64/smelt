import { both, grow, lazy, only } from "./lib.ts";
console.log(lazy.width(), lazy.size, only.size);
grow();
console.log(lazy.width(), lazy.size, only.size, both.next, both.twice());
both.next = 10;
console.log(only.size, both.next, JSON.stringify(only));
export {};
