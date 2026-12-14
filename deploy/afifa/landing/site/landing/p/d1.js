// AF-028 design 1: where the circles meet. With "jr-on" on <html> (set by the inline script beside
// the section) the row of six places is a pinned stage: the circle of four stays in the middle and
// the places travel past behind it. Everything is derived from the scroll position alone, so it
// plays the same forwards, backwards and after a jump. Only transform and opacity change per frame.
(function () {
  "use strict";
  var doc = document.documentElement, root = document.querySelector("[data-jr]");
  if (!root) return;
  function all(s) { return [].slice.call(root.querySelectorAll(s)); }
  var pin = root.querySelector(".jr-pin"), inner = root.querySelector(".jr-in"), frame = root.querySelector(".jr-frame");
  var call = root.querySelector(".jr-call"), circle = root.querySelector(".jr-circle"), badge = root.querySelector(".jr-campus-title");
  var places = all(".jr-place"), tiles = all(".jr-tile"), stops = all(".jr-stop");
  var pics = places.map(function (p) { return p.querySelector(".jr-pic"); });
  var plates = places.map(function (p) { return p.querySelector(".jr-plate"); });
  var names = places.map(function (p) { return p.querySelector(".jr-name"); });
  var rail = root.querySelector(".jr-rail"), fill = root.querySelector(".jr-fill"), mark = root.querySelector(".jr-mark");
  var N = places.length, dir = doc.getAttribute("dir") === "rtl" ? -1 : 1;
  var wanted = doc.classList.contains("jr-on");
  var HOLD = 0.3;   // share of each step during which the place rests before the next one comes in
  var TAIL = 0.5;   // rest on the last place, in steps
  var on = false, top = 0, range = 1, railW = 0, T = [], park = [], cur = -1, drawn = -1, stopCur = -1, vis = false, raf = 0, warmed = false;

  function clamp(x) { return x < 0 ? 0 : x > 1 ? 1 : x; }
  function ease(x) { return x * x * (3 - 2 * x); }

  // The stage needs room: a frame tall enough to show a place above the circle, and a heading that is not cut.
  function fits() {
    if (window.innerHeight < 560) return false;
    return frame.clientHeight >= 220 && inner.scrollHeight <= inner.clientHeight + 2;
  }

  function reset() {
    places.concat(pics, plates, names, tiles, [circle, badge, mark, fill]).forEach(function (el) {
      if (!el) return;
      el.style.transform = ""; el.style.opacity = ""; el.style.visibility = "";
    });
    stops.forEach(function (el) { el.classList.remove("is-cur", "is-done"); });
    park = []; cur = drawn = stopCur = -1; vis = false;
  }

  // stage or plain row?
  function build() {
    reset();
    if (wanted) {
      doc.classList.add("jr-on");
      if (!fits()) doc.classList.remove("jr-on");
    }
    on = doc.classList.contains("jr-on");
    // the plain row shows small pictures: ask for the small files (only matters before they load)
    plates.forEach(function (im) { if (im) im.sizes = on ? "(max-width: 860px) 220vw, 1400px" : "(max-width: 860px) 46vw, 200px"; });
    if (on) measure();
  }

  function measure() {
    reset();
    var r = root.getBoundingClientRect(), c = call.getBoundingClientRect();
    top = r.top + window.scrollY;
    range = Math.max(1, r.height - pin.offsetHeight);
    railW = rail.offsetWidth;
    T = tiles.map(function (t) {
      var b = t.getBoundingClientRect();
      return { el: t, dx: c.left + c.width / 2 - (b.left + b.width / 2), dy: c.top + c.height / 2 - (b.top + b.height / 2) };
    });
  }

  // Pictures parked outside the frame are not "near the viewport" for the browser's lazy loading,
  // so they are fetched and decoded together as the section approaches.
  function warm() {
    if (warmed) return;
    warmed = true;
    all(".jr-plate, .jr-tile img, .jr-circle").forEach(function (im) {
      im.loading = "eager";
      if (im.decode) im.decode().catch(function () {});
    });
  }

  // scroll position -> which place is in the frame (0 .. N-1, with a rest on each)
  function posAt(y) {
    var u = clamp((y - top) / range) * (N - 1 + TAIL), i = Math.floor(u);
    if (i >= N - 1) return N - 1;
    return i + ease(clamp((u - i - HOLD) / (1 - HOLD)));
  }

  function draw(p) {
    if (p === drawn) return;
    drawn = p;
    var i, d, s, q;
    // first stop: four screens, which gather towards the middle as the circle forms
    var g = ease(clamp((p - 0.08) / 0.55));
    pics[0].style.visibility = p < 1.05 ? "visible" : "hidden";
    for (i = 0; i < T.length; i++) {
      s = T[i].el.style;
      s.transform = "translate3d(" + (T[i].dx * g * 0.82).toFixed(1) + "px," + (T[i].dy * g * 0.82).toFixed(1) + "px,0) scale(" + (1 - 0.42 * g).toFixed(3) + ")";
      s.opacity = (1 - clamp((p - 0.3) / 0.3)).toFixed(3);
    }
    names[0].style.opacity = (1 - clamp(p / 0.35)).toFixed(3);
    // the places: each slides across the frame; its picture moves a little slower than its edge
    for (i = 1; i < N; i++) {
      d = i - p; s = places[i].style;
      if (d > 1.12 || d < -1.12) {
        // parked beside the frame: only its picture is hidden, so a screen reader still finds every place name
        q = d > 0 ? 1 : -1;
        if (park[i] !== q) { park[i] = q; pics[i].style.visibility = "hidden"; s.transform = "translate3d(" + (q * 130 * dir) + "%,0,0)"; }
        continue;
      }
      if (park[i] !== 0) { park[i] = 0; pics[i].style.visibility = "visible"; }
      s.transform = "translate3d(" + (d * 100 * dir).toFixed(3) + "%,0,0)";
      plates[i].style.transform = "translate3d(" + (-d * 5.2 * dir).toFixed(3) + "%,0,0) scale(" + (1 + 0.05 * Math.min(1, Math.abs(d))).toFixed(4) + ")";
    }
    // the circle: forms as the screens gather, then leans a little into each move
    var o = ease(clamp((p - 0.38) / 0.42)), m = p > 1 ? Math.sin(Math.PI * (p - Math.floor(p))) : 0;
    circle.style.opacity = o.toFixed(3);
    circle.style.transform = "translate3d(" + (dir * m * 1.3).toFixed(2) + "%," + ((1 - o) * 7 - m * 1.4).toFixed(2) + "%,0) scale(" + (0.9 + 0.1 * o - 0.012 * m).toFixed(4) + ")";
    badge.style.opacity = clamp((p - 1.55) / 0.3).toFixed(3);
    // progress marker
    mark.style.transform = "translate3d(" + (dir * p / (N - 1) * railW).toFixed(1) + "px,0,0)";
    fill.style.transform = "scaleX(" + (p / (N - 1)).toFixed(4) + ")";
    var k = Math.round(p);
    if (k !== stopCur) {
      stops.forEach(function (el, j) { el.classList.toggle("is-cur", j === k); el.classList.toggle("is-done", j < k); });
      stopCur = k;
    }
  }

  function tick() {
    raf = 0;
    if (!on) return;
    var y = window.scrollY, vh = window.innerHeight;
    if (y + vh * 3 >= top && y <= top + range + vh * 3) warm();
    if (y + vh * 1.2 < top || y > top + range + vh) { vis = false; return; }
    var t = posAt(y);
    if (!vis || cur < 0) { cur = t; vis = true; }                       // just came into view: no catching up
    else if (cur !== t) { cur += (t - cur) * 0.2; if (Math.abs(t - cur) < 0.0015) cur = t; else request(); }
    draw(cur);
  }
  function request() { if (!raf) raf = requestAnimationFrame(tick); }

  var resizeTimer = 0, lastW = window.innerWidth, lastH = window.innerHeight;
  function rebuild() { lastW = window.innerWidth; lastH = window.innerHeight; build(); tick(); }
  function remeasure() { if (on) { measure(); tick(); } }
  window.addEventListener("scroll", request, { passive: true });
  window.addEventListener("resize", function () {
    // A phone's address bar sliding away is a resize too. It must never switch between the stage and the
    // plain row (the page would jump under the reader), so only a new width or a clearly different height
    // decides again; a small change of height just measures again.
    var same = window.innerWidth === lastW && Math.abs(window.innerHeight - lastH) < 160;
    clearTimeout(resizeTimer); resizeTimer = setTimeout(same ? remeasure : rebuild, 150);
    if (on) request();
  });
  window.addEventListener("load", rebuild);
  // the rail changes width when the support button appears beside it
  if (window.ResizeObserver) new ResizeObserver(function () { if (on && rail.offsetWidth !== railW) { railW = rail.offsetWidth; drawn = -1; request(); } }).observe(rail);
  if (document.fonts && document.fonts.ready) document.fonts.ready.then(rebuild);
  rebuild();
})();
