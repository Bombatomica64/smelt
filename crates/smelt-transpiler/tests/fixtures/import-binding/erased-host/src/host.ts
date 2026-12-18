const host: typeof globalThis =
  (typeof globalThis === "object" && globalThis) ||
  ((function (this: unknown) {
    return this;
  })() as typeof globalThis);
export { host as Host };
