import * as a from "./a.ts";
import { Leaf } from "./b.ts";

export class Birch extends a.Tree {
  static kind = "birch";
}
export class Fern extends Leaf {
  static kind = "fern";
}
