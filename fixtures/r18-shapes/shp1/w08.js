function h(s, y) { with (s) { return (function () { return typeof Math.pow(NaN, y); })(); } }
try { console.log(h({ NaN: 2n }, 3n)); } catch (e) { console.log(e.constructor.name); }
