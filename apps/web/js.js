// Runs first (classic script): marks that JavaScript is on, so content starts hidden only
// when the page script can reveal it. If main.js never starts, everything is shown.
"use strict";
(function () {
  var root = document.documentElement;
  root.classList.add("js");
  setTimeout(function () {
    if (!root.classList.contains("ready")) root.classList.remove("js");
  }, 3500);
})();
