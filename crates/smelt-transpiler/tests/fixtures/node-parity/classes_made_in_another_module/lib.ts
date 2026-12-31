export type Constructor<T = object> = new (...args: any[]) => T;
const prefix = "tag:";
export function Tagged<T extends Constructor>(Base: T) {
  return class extends Base { tag = prefix; label(): string { return this.tag + "!"; } };
}
export const Both = <T extends Constructor>(Base: T) => Tagged(Base);
