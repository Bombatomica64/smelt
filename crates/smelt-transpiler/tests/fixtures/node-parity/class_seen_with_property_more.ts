export {};
interface Versioned { version: number }
interface Tagged { version: number; tag?: string }
interface Labelled { version: number; label?: string }

// The class has no such static: what the wider type adds is absent.
class Config { static version = 1; }
const versioned: Versioned = Config;
const tagged: Tagged = versioned;
console.log(tagged.version, tagged.tag);

// The class has it under a name its first type leaves out.
class Release { static version = 2; static label = "stable"; }
const release: Versioned = Release;
const labelled: Labelled = Release;
console.log(release.version, labelled.version, labelled.label);

// An object literal at the same types.
const plain: Versioned = { version: 3 };
const seen: Tagged = plain;
seen.tag = "x";
plain.version = 4;
console.log(seen.version, seen.tag, Object.keys(plain).length);
