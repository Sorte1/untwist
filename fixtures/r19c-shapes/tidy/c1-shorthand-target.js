function f(a) { var n = a.length; a = 1; ({ a } = { a: n + 40 }); return a; }
function g(a) { var n = a.length; a = 1; ({ a = 7 } = { a: n }); return a; }
function h(a) { var n = a.length; a = 1; for ({ a } of [{ a: n }]); return a; }
function k(a) { var n = a.length; a = 1; [{ a }] = [{ a: n }]; return a; }
function m(a) { var n = a.length; a = 1; ({ b: { a } } = { b: { a: n } }); return a; }
function o(a) { var n = a.length; a = 1; ({ a, ...n } = { a: n, z: 1 }); return a + JSON.stringify(n); }
console.log(f("xx"), g("xx"), h("xx"), k("xx"), m("xx"), o("xx"));
