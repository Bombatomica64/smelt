import * as kit from "./kit.ts";
import { wide } from "./kit.ts";
@wide class Box { constructor(public size: number) {} }
@wide class Sub extends Box { sub = 1; twice(): number { return this.size * 2; } }
@wide export class Last extends Sub { last = 1; }
function f(box: Box): string { return `${box.size} ${box instanceof Sub} ${box instanceof Last}`; }
console.log(f(new Box(1)), f(new Sub(2)), f(new Last(3)), new Last(4).twice());
@kit.wide class One { one = 1; }
console.log(new One().one, (new One() as any).wide);
