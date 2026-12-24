interface Ring { next: Ring; n: number }
class Link { constructor(public n: number) {} get next(): Ring { return this; } }
const link = new Link(3); console.log(link.next === link);
