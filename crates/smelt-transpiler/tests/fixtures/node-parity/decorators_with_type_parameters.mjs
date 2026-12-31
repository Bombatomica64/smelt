var __runInitializers = (this && this.__runInitializers) || function (thisArg, initializers, value) {
    var useValue = arguments.length > 2;
    for (var i = 0; i < initializers.length; i++) {
        value = useValue ? initializers[i].call(thisArg, value) : initializers[i].call(thisArg);
    }
    return useValue ? value : void 0;
};
var __esDecorate = (this && this.__esDecorate) || function (ctor, descriptorIn, decorators, contextIn, initializers, extraInitializers) {
    function accept(f) { if (f !== void 0 && typeof f !== "function") throw new TypeError("Function expected"); return f; }
    var kind = contextIn.kind, key = kind === "getter" ? "get" : kind === "setter" ? "set" : "value";
    var target = !descriptorIn && ctor ? contextIn["static"] ? ctor : ctor.prototype : null;
    var descriptor = descriptorIn || (target ? Object.getOwnPropertyDescriptor(target, contextIn.name) : {});
    var _, done = false;
    for (var i = decorators.length - 1; i >= 0; i--) {
        var context = {};
        for (var p in contextIn) context[p] = p === "access" ? {} : contextIn[p];
        for (var p in contextIn.access) context.access[p] = contextIn.access[p];
        context.addInitializer = function (f) { if (done) throw new TypeError("Cannot add initializers after decoration has completed"); extraInitializers.push(accept(f || null)); };
        var result = (0, decorators[i])(kind === "accessor" ? { get: descriptor.get, set: descriptor.set } : descriptor[key], context);
        if (kind === "accessor") {
            if (result === void 0) continue;
            if (result === null || typeof result !== "object") throw new TypeError("Object expected");
            if (_ = accept(result.get)) descriptor.get = _;
            if (_ = accept(result.set)) descriptor.set = _;
            if (_ = accept(result.init)) initializers.unshift(_);
        }
        else if (_ = accept(result)) {
            if (kind === "field") initializers.unshift(_);
            else descriptor[key] = _;
        }
    }
    if (target) Object.defineProperty(target, contextIn.name, descriptor);
    done = true;
};
const log = [];
function method(value, context) {
    context.addInitializer(function () { log.push(`method starts`); });
    return function (...args) { log.push(`${this.name}.${String(context.name)}(${args.join()})`); return value.call(this, ...args); };
}
function getter(value, context) {
    return function () { log.push(`${this.name} reads ${String(context.name)}`); return value.call(this); };
}
function kept(target, context) {
    return { set(value) { log.push(`${this.name}.${String(context.name)} is set`); target.set.call(this, value); } };
}
function field(_value, context) {
    context.addInitializer(function () { log.push(`${this.name} has it: ${context.access.has(this)}`); });
    return function (value) { log.push(`${this.name} begins`); return value; };
}
let Person = (() => {
    let _instanceExtraInitializers = [];
    let _age_decorators;
    let _age_initializers = [];
    let _age_extraInitializers = [];
    let _mood_decorators;
    let _mood_initializers = [];
    let _mood_extraInitializers = [];
    let _get_label_decorators;
    let _greet_decorators;
    return class Person {
        static {
            const _metadata = typeof Symbol === "function" && Symbol.metadata ? Object.create(null) : void 0;
            _age_decorators = [field];
            _mood_decorators = [kept];
            _get_label_decorators = [getter];
            _greet_decorators = [method];
            __esDecorate(this, null, _mood_decorators, { kind: "accessor", name: "mood", static: false, private: false, access: { has: obj => "mood" in obj, get: obj => obj.mood, set: (obj, value) => { obj.mood = value; } }, metadata: _metadata }, _mood_initializers, _mood_extraInitializers);
            __esDecorate(this, null, _get_label_decorators, { kind: "getter", name: "label", static: false, private: false, access: { has: obj => "label" in obj, get: obj => obj.label }, metadata: _metadata }, null, _instanceExtraInitializers);
            __esDecorate(this, null, _greet_decorators, { kind: "method", name: "greet", static: false, private: false, access: { has: obj => "greet" in obj, get: obj => obj.greet }, metadata: _metadata }, null, _instanceExtraInitializers);
            __esDecorate(null, null, _age_decorators, { kind: "field", name: "age", static: false, private: false, access: { has: obj => "age" in obj, get: obj => obj.age, set: (obj, value) => { obj.age = value; } }, metadata: _metadata }, _age_initializers, _age_extraInitializers);
            if (_metadata) Object.defineProperty(this, Symbol.metadata, { enumerable: true, configurable: true, writable: true, value: _metadata });
        }
        name = (__runInitializers(this, _instanceExtraInitializers), "ada");
        age = __runInitializers(this, _age_initializers, 36);
        #mood_accessor_storage = (__runInitializers(this, _age_extraInitializers), __runInitializers(this, _mood_initializers, "ok"));
        get mood() { return this.#mood_accessor_storage; }
        set mood(value) { this.#mood_accessor_storage = value; }
        get label() { return `${this.name}/${this.age}`; }
        greet(other, times) { return `${this.name} to ${other}`.repeat(times); }
        constructor() {
            __runInitializers(this, _mood_extraInitializers);
        }
    };
})();
const p = new Person();
p.mood = "well";
console.log(p.greet("bob", 2), p.label.length, p.mood, p.age + 1);
console.log(log.join("; "));
export {};
