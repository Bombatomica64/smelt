import { beside, count, half, inherited, named, sides, sum, title } from "./reads.ts";
import { Named, Shape } from "./shapes.ts";

const shape = new Shape("one");
shape.other = new Shape("two");
const other = new Named("three");
other.sides = 5;
console.log(sides(shape), count(shape), named(shape), beside(shape), half(shape), sum(shape));
console.log(title(other), inherited(other));
console.log(sides(), count(), named(), beside(), half(), title(), inherited());
