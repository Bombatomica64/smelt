// `delete`, an optional property, a list held by the object.
interface NoteA { kind: "a"; note?: string }
interface NoteB { kind: "b"; note?: string }
function dropNote(s: NoteA | NoteB): boolean { return delete s.note; }
interface PutA { kind: "a"; note?: string }
interface PutB { kind: "b"; note?: string }
function putNote(s: PutA | PutB): void { s.note = "put"; }
interface TagsA { kind: "a"; tags: string[] }
interface TagsB { kind: "b"; tags: string[] }
function addTag(s: TagsA | TagsB): void { s.tags.push("x"); }

// A key only the run knows, and a value read from the object written.
interface SidesA { kind: "a"; size: number; width: number }
interface SidesB { kind: "b"; size: number; width: number }
function putSide(s: SidesA | SidesB, key: "size" | "width", value: number): void { s[key] = value; }
interface AcrossA { kind: "a"; size: number; width: number }
interface AcrossB { kind: "b"; size: number; width: number }
function across(s: AcrossA | AcrossB): void { s.size = s.width; }

// A class beside an object type, and a class whose property is a setter.
class Plant { size = 1; grow(): void { this.size += 1; } }
interface Stone { size: number; stone: boolean }
function setSize(s: Plant | Stone): void { s.size = 7; }
class Doubled {
  private inner = 1;
  get size(): number { return this.inner; }
  set size(value: number) { this.inner = value * 2; }
}
interface Single { size: number; single: boolean }
function viaSetter(s: Doubled | Single): void { s.size = 5; }

// A module variable.
interface ShownA { size: number; first: boolean }
interface ShownB { size: number; second: boolean }
let shown: ShownA | ShownB = { size: 0, first: true };
function show(s: ShownA | ShownB): void { shown = s; }
function growShown(): void { shown.size = 9; }

function main(): void {
  const noteA: NoteA = { kind: "a", note: "a" };
  const noteB: NoteB = { kind: "b", note: "b" };
  console.log(dropNote(noteA), noteA.note, "note" in noteA, noteB.note, JSON.stringify(noteA));
  console.log(dropNote(noteB), "note" in noteB, Object.keys(noteB).join());
  const putA: PutA = { kind: "a" };
  const putB: PutB = { kind: "b", note: "b" };
  putNote(putA);
  putNote(putB);
  console.log(putA.note, putB.note, JSON.stringify(putA));
  const tagsA: TagsA = { kind: "a", tags: [] };
  addTag(tagsA);
  console.log(tagsA.tags.length);

  const sidesA: SidesA = { kind: "a", size: 1, width: 1 };
  const sidesB: SidesB = { kind: "b", size: 2, width: 2 };
  putSide(sidesA, "size", 3);
  putSide(sidesB, "width", 4);
  console.log(sidesA.size, sidesA.width, sidesB.size, sidesB.width);
  const acrossB: AcrossB = { kind: "b", size: 1, width: 5 };
  across(acrossB);
  console.log(acrossB.size, acrossB.width);

  const plant = new Plant();
  const stone: Stone = { size: 1, stone: true };
  setSize(plant);
  setSize(stone);
  plant.grow();
  console.log(plant.size, stone.size);
  const doubled = new Doubled();
  const single: Single = { size: 1, single: true };
  viaSetter(doubled);
  viaSetter(single);
  console.log(doubled.size, single.size);

  const first: ShownA = { size: 1, first: true };
  const second: ShownB = { size: 2, second: true };
  show(first);
  growShown();
  show(second);
  growShown();
  console.log(first.size, second.size);
}
main();
