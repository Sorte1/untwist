function t(f){ try { var r = f(); console.log(typeof r, String(r)); } catch (e) { console.log(e.constructor.name); } }
t(function () { with ({ NaN: 2n }) { return Math.pow(NaN, 3n); } });
