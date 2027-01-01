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
function typed(value, context) {
    log.push(String(context.name));
    return function (mode) { return `<${value.call(this, mode)}>`; };
}
function flipped(value, _context) {
    return function (mode) { return value.call(this, mode === "on" ? "off" : "on"); };
}
function first(_value, _context) {
    return (mode) => (mode === "on" ? "off" : mode);
}
function kept(value, _context) {
    return { get() { return value.get.call(this); }, set(mode) { value.set.call(this, mode); } };
}
let Switch = (() => {
    let _staticExtraInitializers = [];
    let _instanceExtraInitializers = [];
    let _static_say_decorators;
    let _static_flip_decorators;
    let _static_start_decorators;
    let _static_start_initializers = [];
    let _static_start_extraInitializers = [];
    let _run_decorators;
    let _mode_decorators;
    let _mode_initializers = [];
    let _mode_extraInitializers = [];
    let _state_decorators;
    let _state_initializers = [];
    let _state_extraInitializers = [];
    return class Switch {
        static {
            const _metadata = typeof Symbol === "function" && Symbol.metadata ? Object.create(null) : void 0;
            _static_say_decorators = [typed];
            _static_flip_decorators = [flipped];
            _run_decorators = [typed];
            _mode_decorators = [first];
            _state_decorators = [kept];
            _static_start_decorators = [first];
            __esDecorate(this, null, _static_say_decorators, { kind: "method", name: "say", static: true, private: false, access: { has: obj => "say" in obj, get: obj => obj.say }, metadata: _metadata }, null, _staticExtraInitializers);
            __esDecorate(this, null, _static_flip_decorators, { kind: "method", name: "flip", static: true, private: false, access: { has: obj => "flip" in obj, get: obj => obj.flip }, metadata: _metadata }, null, _staticExtraInitializers);
            __esDecorate(this, null, _run_decorators, { kind: "method", name: "run", static: false, private: false, access: { has: obj => "run" in obj, get: obj => obj.run }, metadata: _metadata }, null, _instanceExtraInitializers);
            __esDecorate(this, null, _state_decorators, { kind: "accessor", name: "state", static: false, private: false, access: { has: obj => "state" in obj, get: obj => obj.state, set: (obj, value) => { obj.state = value; } }, metadata: _metadata }, _state_initializers, _state_extraInitializers);
            __esDecorate(null, null, _static_start_decorators, { kind: "field", name: "start", static: true, private: false, access: { has: obj => "start" in obj, get: obj => obj.start, set: (obj, value) => { obj.start = value; } }, metadata: _metadata }, _static_start_initializers, _static_start_extraInitializers);
            __esDecorate(null, null, _mode_decorators, { kind: "field", name: "mode", static: false, private: false, access: { has: obj => "mode" in obj, get: obj => obj.mode, set: (obj, value) => { obj.mode = value; } }, metadata: _metadata }, _mode_initializers, _mode_extraInitializers);
            if (_metadata) Object.defineProperty(this, Symbol.metadata, { enumerable: true, configurable: true, writable: true, value: _metadata });
        }
        last = (__runInitializers(this, _instanceExtraInitializers), "off");
        static say(mode) { return "static " + mode; }
        static flip(mode) { return "flip " + mode; }
        run(mode) { const was = this.last; this.last = mode; return was + ">" + mode; }
        mode = __runInitializers(this, _mode_initializers, "on");
        #state_accessor_storage = (__runInitializers(this, _mode_extraInitializers), __runInitializers(this, _state_initializers, "on"));
        get state() { return this.#state_accessor_storage; }
        set state(value) { this.#state_accessor_storage = value; }
        static start = (__runInitializers(this, _staticExtraInitializers), __runInitializers(this, _static_start_initializers, "on"));
        plain(mode) { const was = this.last; this.last = mode; return was + ">" + mode; }
        constructor() {
            __runInitializers(this, _state_extraInitializers);
        }
        static {
            __runInitializers(this, _static_start_extraInitializers);
        }
    };
})();
console.log(log.join());
const one = new Switch();
const two = new Switch();
console.log(Switch.say("on"), Switch.flip("on"), one.run("on"), one.run("off"), one.mode, one.state, Switch.start);
one.state = "off";
console.log(one.state, two.state);
console.log(one.run.call(two, "on"), two.last, one.last, one.plain.call(two, "off"), two.last, one.last);
const held = one.run;
const say = Switch.say;
console.log(held.call(two, "on"), two.last, say("off"), say.call(Switch, "on"));
export {};
