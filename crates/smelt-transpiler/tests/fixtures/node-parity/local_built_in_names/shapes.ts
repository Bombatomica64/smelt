export class URL { constructor(public href: string) {} show() { return "mine " + this.href; } }
export const mine = new URL("a");
