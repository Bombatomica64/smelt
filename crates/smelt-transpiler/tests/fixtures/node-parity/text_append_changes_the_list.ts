// A piece whose own `toString` changes the list it is read from, appended to a
// module variable while the list is walked.
class Tag {
  name: string;
  constructor(name: string) { this.name = name; }
  toString(): string {
    if (tags.length > 3) tags.pop();
    return "<" + this.name + ":" + tags.length + ">";
  }
}
class Twin {
  name: string;
  constructor(name: string) { this.name = name; }
  toString(): string {
    if (twins.length < 5) twins.push(new Twin(this.name + "+"));
    return this.name;
  }
}
const tags: Tag[] = ["a", "b", "c", "d", "e", "f"].map((name) => new Tag(name));
const twins: Twin[] = [new Twin("x"), new Twin("y")];
let text = "";

function byIndex(): void {
  for (let i = 0; i < tags.length; i++) text += tags[i];
}
function byItem(): void {
  for (const twin of twins) text += twin;
}
function inTemplate(): void {
  for (let i = 0; i < tags.length; i++) text += `${tags[i]},`;
}
function joined(): void {
  text += twins.join("|");
}

byIndex();
console.log(text, tags.length);
byItem();
console.log(text, twins.length);
tags.push(new Tag("g"), new Tag("h"));
inTemplate();
console.log(text, tags.length);
twins.length = 3;
joined();
console.log(text, twins.length);
