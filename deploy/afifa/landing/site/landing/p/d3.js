// AF-028 design 3: the index rail marks the section in view.
(function () {
  "use strict";
  var links = {};
  document.querySelectorAll(".index a").forEach(function (a) { links[a.getAttribute("href").slice(1)] = a; });
  var ids = Object.keys(links);
  if (!ids.length || !("IntersectionObserver" in window)) return;
  var seen = {};
  function mark() {
    var cur = null;
    ids.forEach(function (id) { if (seen[id]) cur = cur || id; });
    if (!cur) return;
    ids.forEach(function (id) {
      if (id === cur) links[id].setAttribute("aria-current", "true"); else links[id].removeAttribute("aria-current");
    });
  }
  var io = new IntersectionObserver(function (es) {
    es.forEach(function (x) { seen[x.target.id] = x.isIntersecting; });
    mark();
  }, { rootMargin: "-35% 0px -55% 0px" });
  ids.forEach(function (id) { var el = document.getElementById(id); if (el) io.observe(el); });
})();
