// Kairo boot guard (classic script, runs before the app module). If the interface fails to
// start, the intro must never be left covering a dead window: remove it and say so.
"use strict";
(function () {
  var started = function () { return window.__kairoStarted === true; };
  function rescue(message) {
    var intro = document.getElementById("intro");
    if (intro && intro.parentNode) intro.parentNode.removeChild(intro);
    if (document.body) {
      document.body.classList.remove("intro-on");
      document.body.classList.add("ready");
    }
    var banner = document.getElementById("fatal");
    var text = document.getElementById("fatalText");
    if (message && banner && text) {
      text.textContent = message;
      banner.hidden = false;
    }
  }
  window.addEventListener("error", function (e) {
    rescue("Kairo's interface hit an error (" + (e.message || "unknown") + "). Restart Kairo; your data is safe.");
  });
  window.addEventListener("unhandledrejection", function (e) {
    var r = e.reason;
    var msg = typeof r === "string" ? r : (r && r.message) || "unknown";
    rescue("Kairo's interface hit an error (" + msg + "). Restart Kairo; your data is safe.");
  });
  document.addEventListener("DOMContentLoaded", function () {
    setTimeout(function () {
      if (!started()) rescue("Kairo's interface didn't start. Restart Kairo; your data is safe.");
      else if (!document.body.classList.contains("ready")) rescue("");
    }, 6000);
  });
})();
