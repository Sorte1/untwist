function a() { var h = ['alpha', 'beta', 'gamma', 'delta']; a = function () { return h; }; return a(); }
function b(c, d) {
  c = c - 0x0;
  var e = a();
  var f = e[c];
  if (b['init'] === undefined) {
    b['memo'] = {}, b['init'] = !![];
  }
  var i = b['memo'][c];
  if (d === 'bad') { if (i !== undefined) b['memo'][c] = f + '!'; throw 'T'; }
  return i === undefined ? b['memo'][c] = f : f = i, f;
}
console.log(b(0x1, 'good'));
function y() { return b(0x0, 'good'); }
function x() { try { return b(0x0, 'bad'); } catch (e) { return 'caught'; } }
console.log(y(), x(), y());
