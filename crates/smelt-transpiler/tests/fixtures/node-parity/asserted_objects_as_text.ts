// An object asserted present converts itself; an absent one is the word for it.
class Label {
  constructor(public text: string) {}
  toString(): string { return `<${this.text}>`; }
}
interface Slot { label?: Label; other: Label | null; many: (Label | undefined)[]; when?: Date }
const full: Slot = { label: new Label("a"), other: new Label("b"), many: [new Label("c"), undefined], when: new Date(NaN) };
const empty: Slot = { other: null, many: [undefined] };
for (const slot of [full, empty]) {
  console.log(`${slot.label!} ${slot.other!} ${slot.many[0]!} ${slot.when!}`);
  console.log(String(slot.label!), String(slot.other!), String(slot.many[0]!));
  console.log("" + slot.label! + slot.other!);
  console.log([slot.label!, slot.other!].join("-"), `${[slot.label!]}`, `${slot.many}`);
}
const held = new Map<string, Label>([["k", new Label("m")]]);
console.log(`${held.get("k")!} ${held.get("x")!}`);
export {};
