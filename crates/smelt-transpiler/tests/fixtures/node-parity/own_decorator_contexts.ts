// The program's own types with the names the library gives what a decorator is told.
// A ClassMethodDecoratorContext in a comment is none.
import { make, type DecoratorContext as Other } from "./other.ts";
class DecoratorContext { constructor(public n: number) {} twice(): number { return this.n * 2; } }
type ClassMethodDecoratorContext = { name: number; tags: string[] };
interface ClassFieldDecoratorContext<A, B> { a: A; b: B }
const other: Other = make(3);
const method: ClassMethodDecoratorContext = { name: 4, tags: ["x", "y"] };
const field: ClassFieldDecoratorContext<number, string> = { a: 1, b: "b" };
const text = "ClassGetterDecoratorContext";
console.log(new DecoratorContext(4).twice(), other, new DecoratorContext(5));
console.log(method.name + 1, JSON.stringify(method), field.a + field.b.length, text.length);
