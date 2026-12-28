console.log("ns runs");
export let k = 1;
export const up = () => { k++; };
export class C { constructor(readonly v: number) {} twice() { return this.v * 2; } }
