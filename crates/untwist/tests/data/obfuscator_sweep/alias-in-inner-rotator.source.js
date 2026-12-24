const settings = { left: 1, right: 2 };
function describe(item) {
  return item.left + " of " + item.right;
}
function count(item) {
  return Object.keys(item).length;
}
console.log("settings", describe(settings));
console.log("label", count(settings));
