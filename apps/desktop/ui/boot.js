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
  // After a successful start, a stray error is logged, not shown as "restart Kairo".
  var running = function () { return started() && document.body && document.body.classList.contains("ready"); };
  window.addEventListener("error", function (e) {
    if (running()) { console.error(e.error || e.message); return; }
    rescue("Kairo's interface hit an error while starting (" + (e.message || "unknown") + "). Restart Kairo; your data is safe.");
  });
  window.addEventListener("unhandledrejection", function (e) {
    var r = e.reason;
    if (running()) { console.error(r); return; }
    var msg = typeof r === "string" ? r : (r && r.message) || "unknown";
    rescue("Kairo's interface hit an error while starting (" + msg + "). Restart Kairo; your data is safe.");
  });
  document.addEventListener("DOMContentLoaded", function () {
    setTimeout(function () {
      if (!started()) rescue("Kairo's interface didn't start. Restart Kairo; your data is safe.");
      else if (!document.body.classList.contains("ready")) rescue("");
    }, 6000);
  });
})();
