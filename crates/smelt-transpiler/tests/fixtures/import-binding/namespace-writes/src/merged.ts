// A namespace merged with a class adds members an importer assigns.
export class Tally { static made = 0; }
export namespace Tally {
  export let count = 0;
  export function seen(): number { return count; }
}
