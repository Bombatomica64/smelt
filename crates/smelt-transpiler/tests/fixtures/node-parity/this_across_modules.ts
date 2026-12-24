// The base, the subclass and the caller of a `this` method are in three modules.
import { Query } from "./this_across_modules/query.ts";
import { Select, shared } from "./this_across_modules/select.ts";

class Paged extends Select {
  page = 1;
  at(page: number): this { this.page = page; return this; }
  override where(part: string): this { return super.where(part + "!"); }
}
const paged = new Paged().where("a").limit(3).at(2).where("b");
console.log(paged.parts.join(), paged.rows, paged.page);
console.log(paged.owner() === paged, paged.owner()?.at(5).page, new Paged().owner());
console.log(shared.where("again").limit(8).rows, shared.parts.join());
const held: Query = paged;
console.log(held.where("c") === paged, paged.parts.at(-1));
