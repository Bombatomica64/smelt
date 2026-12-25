import { lives, type Named, type Tagged } from "./main.ts";
export class Animal { name = "c"; legs = 4; }
export class Cat extends Animal { lives = 9; tag: string; constructor(tag = "t") { super(); this.tag = tag; } meow(): string { return this.name + this.lives; } label(t: Tagged): string { return t instanceof Cat ? t.tag + t.meow() : t.tag; } other(n: Named): number { return n instanceof Cat ? n.lives + lives(n) : 0; } }
