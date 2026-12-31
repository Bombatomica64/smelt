// A class can be given for `T extends Named` when it has the members, also when it does not say so.
interface Named { name: string; greet(other: string): string }
function hello<T extends Named>(value: T, times: number): T {
  for (let at = 0; at < times; at += 1) console.log(value.name, value.greet(`${at}`));
  return value;
}
class Person { name = "ada"; age = 36; greet(other: string): string { return `${this.name}, ${this.age}, greets ${other}`; } }
class Robot { constructor(readonly name: string, public parts: string[]) {} greet(other: string): string { this.parts.push(other); return `beep ${other}`; } }
class Declared implements Named { name = "said so"; greet(other: string): string { return other.toUpperCase(); } }
console.log(hello(new Person(), 1).age + 1);
const robot = new Robot("r2", ["arm"]);
console.log(hello(robot, 2) === robot, robot.parts.join("|"));
hello(new Declared(), 1);
