function twice(value: any, _context: any): any {
  return function (this: any, name: string): string {
    return "replaced " + value.call(this, name);
  };
}
function louder(value: any, _context: any): any {
  return function (this: any): string {
    return "replaced " + value.call(this);
  };
}
function trimmed(value: any, _context: any): any {
  return function (this: any, text: string): void {
    value.call(this, "replaced " + text);
  };
}
class Example {
  name: string = "one";
  @twice
  static make(name: string): string {
    return "made " + name;
  }
  @louder
  get title(): string {
    return "title of " + this.name;
  }
  @trimmed
  set label(text: string) {
    this.name = text;
  }
}
const example: Example = new Example();
console.log(Example.make("a"));
console.log(example.title);
example.label = "two";
console.log(example.name);
