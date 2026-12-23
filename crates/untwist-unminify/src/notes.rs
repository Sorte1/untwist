use untwist_core::catalogue;

pub const LET_TO_CONST_SCOPE_HAZARD: &str = "let declarations kept: the program contains a direct \
     eval or a with statement, so a binding the scoping tables call constant may still be written";

pub const UNWRAP_COMMA_CALL_SCOPE_HAZARD: &str = "comma calls kept: the program contains a direct \
     eval or a with statement, so an identifier callee may resolve through an object environment \
     that supplies a receiver the unwrapped call would lose";

pub const UNTRANSPILE_SCOPE_HAZARD: &str = "transpiler helpers kept: the program contains a \
     direct eval or a with statement, so a helper binding may be rebound where the scoping tables \
     cannot see it";

pub const UNTRANSPILE_BUILTINS_WRITTEN: &str = "transpiler helpers kept: the program writes to a \
     built-in the helpers rely on (Object, Array, Function, Symbol, String, a prototype of one, or \
     the global object)";

pub const UNTRANSPILE_UNKNOWN_HELPER: &str = "a transpiler helper whose body matches no known \
     version was left in place";

pub const UNTRANSPILE_OBJECT_REST_KEPT: &str = "object rest helpers kept: rest copies own \
     enumerable keys through [[Set]] and a key list read before copying, which object rest syntax \
     does not";

pub const UNTRANSPILE_CLASS_PROTOTYPE_OPEN: &str = "transpiled classes kept: the class helper \
     leaves the prototype property writable, which a class does not";

pub const UNTRANSPILE_MACHINE_KEPT: &str = "a transpiled generator was kept: its state machine \
     does not map onto structured statements (or uses the machine state in a way the structuring \
     cannot prove)";

pub const UNTRANSPILE_ASYNC_KEPT: &str = "a transpiled async function was kept: its receiver, \
     arguments, parameters or bindings would change meaning as an async function";

pub const UNTRANSPILE_HELPER_UNTRUSTED: &str = "a transpiler helper was left in place: its \
     binding may hold something else when a call runs (a script-level helper the global object \
     can replace, a shared `this && this.x` definition outside a module, or a var helper whose \
     initialiser may not have run first)";

pub const UNTRANSPILE_CLOSURE_KEPT: &str = "Closure Compiler polyfill registrations kept: \
     the program may write a built-in they test, or one of them may install a polyfill over a \
     built-in node has";

pub const UNTRANSPILE_CLOSURE_SHARED: &str = "Closure Compiler runtime and polyfills kept: \
     another input given in the same run may write a built-in they rely on, or uses one of the \
     runtime's names; if the files do not depend on each other, run them one at a time to have \
     the runtime removed";

pub const UNTRANSPILE_CLOSURE_CLASS_KEPT: &str = "Closure Compiler classes kept as \
     functions: a class is called without new, has its prototype written or listed, is used before \
     its definition, or its constructor or methods may behave differently as strict code";

pub const UNTRANSPILE_CLOSURE_GENERATOR_KEPT: &str = "Closure Compiler generator or async state \
     machines kept: a program reads this, arguments or its context other than through the runtime's \
     calls, jumps past a finally block, enters a finally block at a depth its place does not have, \
     or an address does not keep the handlers a restored try statement would give it";

pub const UNTRANSPILE_CLOSURE_LOOP_KEPT: &str = "Closure Compiler per-iteration loop objects \
     kept: the object is read or written other than through its properties and the closures it is \
     passed to, or a binding it would become could not be declared in the loop";

catalogue!(
    ALL_NOTES,
    LET_TO_CONST_SCOPE_HAZARD,
    UNWRAP_COMMA_CALL_SCOPE_HAZARD,
    UNTRANSPILE_SCOPE_HAZARD,
    UNTRANSPILE_BUILTINS_WRITTEN,
    UNTRANSPILE_UNKNOWN_HELPER,
    UNTRANSPILE_OBJECT_REST_KEPT,
    UNTRANSPILE_CLASS_PROTOTYPE_OPEN,
    UNTRANSPILE_MACHINE_KEPT,
    UNTRANSPILE_ASYNC_KEPT,
    UNTRANSPILE_HELPER_UNTRUSTED,
    UNTRANSPILE_CLOSURE_KEPT,
    UNTRANSPILE_CLOSURE_SHARED,
    UNTRANSPILE_CLOSURE_CLASS_KEPT,
    UNTRANSPILE_CLOSURE_GENERATOR_KEPT,
    UNTRANSPILE_CLOSURE_LOOP_KEPT
);
