(function(P){ var c = P.w; if (c === console) { arguments.callee({get w(){return 1}}); } process.stdout.write(typeof c + "\n") })({get w(){return console}});
