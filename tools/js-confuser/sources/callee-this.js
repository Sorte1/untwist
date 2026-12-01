"use strict";
function make() {
  return function () {
    return this === undefined ? "undef" : "has-this";
  };
}
function greet(name) {
  return "hello, " + name;
}
console.log(greet("ada"), make()(), make()(), make()());
