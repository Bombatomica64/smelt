export {};
interface Versioned { version: number }
interface Tagged { version: number; tag?: string }
interface Listed { version: number; tag?: string; notes?: string[] }

// A class seen as an object is the class: its statics, and what is assigned to it.
class Config { static version = 1; static bump(): void { Config.version += 1; } }
const versioned: Versioned = Config;
const tagged: Tagged = versioned;
Config.bump();
console.log(versioned.version, tagged.version, tagged.tag, "tag" in tagged);
tagged.version = 7;
tagged.tag = "seven";
const again: Tagged = Config;
console.log(Config.version, versioned.version, again.tag, "tag" in again);
const listed: Listed = again;
listed.notes = ["a"];
listed.notes.push("b");
console.log(listed.tag, listed.notes, (Config as Listed).notes?.length);
delete again.tag;
console.log(tagged.tag, "tag" in listed);

// Each class has its own.
class Other { static version = 2; }
const other: Tagged = Other;
other.tag = "other";
console.log(tagged.tag, other.tag, other.version);
function label(all: Tagged[]): string { return all.map((one) => one.tag ?? "none").join(); }
console.log(label([other, tagged, { version: 3, tag: "literal" }]));

// Code without types sees the same object, and may assign another type.
class Open { static version = 3; }
const open: Tagged = Open;
const loose: any = Open;
open.tag = "typed";
console.log(loose.tag, Object.keys(loose).join(), loose === (open as unknown));
loose.tag = "loose";
console.log(open.tag);
loose.tag = 5;
console.log(String(open.tag), open.tag === loose.tag);

// A class is a function however often it is handed on.
interface Labeled { label: string }
interface More { label: string; extra?: number }
class Holder { static label = "static"; }
const seen: Labeled[] = [Holder, { label: "plain" }];
for (const one of seen) {
  const more: More = one;
  more.label += "!";
  console.log(typeof more, more instanceof Function, more.label, one.label);
}
console.log(Holder.label);

// A static, a method and the name of the class are no absent properties.
interface Named { version: number; name?: string; make?: unknown }
class Factory { static version = 4; static make(): string { return "made"; } }
const factory: Named = Factory;
console.log(factory.name, typeof factory.make, factory.version);
