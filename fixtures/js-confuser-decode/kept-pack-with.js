(function(P){ var o = {console: 1}; with(o){ process.stdout.write(String(P.w === o.console) + "\n") } })({get w(){return console}});
