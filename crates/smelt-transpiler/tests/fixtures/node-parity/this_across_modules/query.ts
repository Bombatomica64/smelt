export class Query {
  parts: string[] = [];
  where(part: string): this { this.parts.push(part); return this; }
  owner(): this | null { return this.parts.length > 0 ? this : null; }
}
