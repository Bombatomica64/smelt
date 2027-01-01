export class Root { static made = 0; static get kind(): string { return "root " + this.made; } static set kind(v: string) { this.made = v.length; } static describe() { return this.name + ":" + this.kind; } }
export class Shape extends Root { constructor(public side: number) { super(); Shape.made++; } static unit = 1; static create(n: number) { return new this(n * this.unit); } }
