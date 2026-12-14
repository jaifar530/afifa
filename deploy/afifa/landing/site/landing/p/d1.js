// AF-028 design 1, part one: entrances. Elements marked data-rv (d1.css, "entrances") come in once as they
// scroll into view. The stylesheet alone hides nothing: this script hides what is still below the fold when
// it starts (.rv-h) and starts each move (.rv-a) when enough of the element is on screen. What is already
// on screen, or above it, is left as it is. If the script cannot run, or motion is reduced, the page is simply there.
(function () {
  "use strict";
  if (!("IntersectionObserver" in window) || !window.matchMedia || matchMedia("(prefers-reduced-motion: reduce)").matches) return;
  var wait = [], io = null;
  function drop(el) { var i = wait.indexOf(el); if (i >= 0) wait.splice(i, 1); if (io) io.unobserve(el); }
  function show(el) { drop(el); el.classList.remove("rv-h"); }
  function showAll() { wait.slice().forEach(show); }
  function play(el, k) {
    drop(el);
    if (k) el.style.setProperty("--rv-d", Math.min(k, 6) * 80 + "ms");
    el.classList.add("rv-a"); el.classList.remove("rv-h");
    // when every move in it is over, the element is exactly as the page was written
    var done = function () { el.classList.remove("rv-a"); el.style.removeProperty("--rv-d"); };
    var run = el.getAnimations && window.Promise ? el.getAnimations({ subtree: true }) : null;
    if (run) Promise.all(run.map(function (a) { return a.finished; })).then(done, done);
    else setTimeout(done, 2600);
  }
  try {
    var vh = window.innerHeight;
    [].forEach.call(document.querySelectorAll("[data-rv]"), function (el) {
      if (el.getBoundingClientRect().top < vh) return;
      el.classList.add("rv-h"); wait.push(el);
    });
    io = new IntersectionObserver(function (entries) {
      try {
        // several arriving together (a row of cards) follow one another, in reading order
        var k = 0;
        entries.forEach(function (e) { if (e.intersectionRatio > 0.1 && wait.indexOf(e.target) >= 0) play(e.target, k++); });
        // whatever was jumped over and now lies above the screen is simply there when the reader scrolls back up
        wait.slice().forEach(function (el) { if (el.getBoundingClientRect().bottom < 0) show(el); });
      } catch (err) { showAll(); }
    }, { threshold: 0.12 });
    wait.forEach(function (el) { io.observe(el); });
    window.addEventListener("beforeprint", showAll);
  } catch (err) { showAll(); }
})();

// AF-028 design 1, part two: where the circles meet. With "jr-on" on <html> (set by the inline script beside
// the section) the row of six places is a pinned stage: the circle of four stays in the middle and
// the places travel past behind it. Everything is derived from the scroll position alone, so it
// plays the same forwards, backwards and after a jump. Only transform and opacity change per frame.
(function () {
  "use strict";
  var doc = document.documentElement, root = document.querySelector("[data-jr]");
  if (!root) return;
  function all(s) { return [].slice.call(root.querySelectorAll(s)); }
  var pin = root.querySelector(".jr-pin"), inner = root.querySelector(".jr-in"), frame = root.querySelector(".jr-frame");
  var desk = root.querySelector(".jr-desk"), deskImg = root.querySelector(".jr-desk-img"), screen = root.querySelector(".jr-screen"), ui = root.querySelector(".jr-ui");
  var circle = root.querySelector(".jr-circle"), badge = root.querySelector(".jr-campus-title");
  var places = all(".jr-place"), tiles = all(".jr-tile"), mics = all(".jr-mic"), stops = all(".jr-stop");
  var pics = places.map(function (p) { return p.querySelector(".jr-pic"); });
  var plates = places.map(function (p) { return p.querySelector(".jr-plate"); });
  var names = places.map(function (p) { return p.querySelector(".jr-name"); });
  var rail = root.querySelector(".jr-rail"), fill = root.querySelector(".jr-fill"), mark = root.querySelector(".jr-mark");
  var N = places.length, dir = doc.getAttribute("dir") === "rtl" ? -1 : 1;
  var wanted = doc.classList.contains("jr-on");
  var HOLD = 0.3;   // share of a step during which the place rests before the next one comes in
  var TAIL = 0.5;   // rest on the last place, in steps
  var FIRST = 1.3;  // length of the first step (the call becomes the circle), in steps; d1.css gives it the room
  var ZOOM = 1.32;  // how far the view moves in on the laptop screen
  // where each of the four sits in the circle picture (share of its width and height), in tile order
  var SEAT = [[0.165, 0.27], [0.37, 0.2], [0.64, 0.22], [0.845, 0.27]];
  var on = false, top = 0, range = 1, railW = 0, Z = null, T = [], park = [], cur = -1, drawn = -1, stopCur = -1, vis = false, raf = 0, warmed = false, call = -1;

  function clamp(x) { return x < 0 ? 0 : x > 1 ? 1 : x; }
  function ease(x) { return x * x * (3 - 2 * x); }

  // The stage needs room: a frame tall enough to show a place above the circle, and a heading that is not cut.
  function fits() {
    if (window.innerHeight < 560) return false;
    return frame.clientHeight >= 220 && inner.scrollHeight <= inner.clientHeight + 2;
  }

  function reset() {
    places.concat(pics, plates, names, tiles, mics, [circle, badge, mark, fill, desk, deskImg, ui]).forEach(function (el) {
      if (!el) return;
      el.style.transform = ""; el.style.opacity = ""; el.style.visibility = "";
    });
    stops.forEach(function (el) { el.classList.remove("is-cur", "is-done"); });
    park = []; cur = drawn = stopCur = -1; vis = false; call = -1;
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
    deskImg.sizes = on ? "(max-width: 860px) 160vw, 1140px" : "(max-width: 860px) 80vw, 340px";
    if (on) measure();
  }

  // Everything is measured at rest (no transforms) and kept relative to the inside of the frame.
  function measure() {
    reset();
    var r = root.getBoundingClientRect(), f = frame.getBoundingClientRect(), x0 = f.left + frame.clientLeft, y0 = f.top + frame.clientTop;
    var s = screen.getBoundingClientRect(), d = desk.getBoundingClientRect(), c = circle.getBoundingClientRect();
    top = r.top + window.scrollY;
    range = Math.max(1, r.height - pin.offsetHeight);
    railW = rail.offsetWidth;
    // the view moves in on the middle of the laptop screen
    Z = { x: s.left + s.width / 2 - x0, y: s.top + s.height / 2 - y0, ex: d.left - x0, ey: d.top - y0 };
    T = tiles.map(function (t, k) {
      var b = t.getBoundingClientRect();
      return { el: t, x: b.left + b.width / 2 - x0, y: b.top + b.height / 2 - y0,
        tx: c.left + c.width * SEAT[k][0] - x0, ty: c.top + c.height * SEAT[k][1] - y0, s: c.width * 0.19 / b.width };
    });
  }

  // Pictures parked outside the frame are not "near the viewport" for the browser's lazy loading,
  // so they are fetched and decoded together as the section approaches.
  function warm() {
    if (warmed) return;
    warmed = true;
    all(".jr-plate, .jr-desk-img, .jr-tile img, .jr-circle").forEach(function (im) {
      im.loading = "eager";
      if (im.decode) im.decode().catch(function () {});
    });
  }

  // scroll position -> which place is in the frame (0 .. N-1, with a rest on each)
  function posAt(y) {
    var u = clamp((y - top) / range) * (N - 2 + FIRST + TAIL), i;
    if (u < FIRST) return ease(clamp((u - HOLD) / (FIRST - HOLD)));
    u -= FIRST - 1; i = Math.floor(u);
    if (i >= N - 1) return N - 1;
    return i + ease(clamp((u - i - HOLD) / (1 - HOLD)));
  }

  // First stop: a video call on a laptop. The view moves in on the screen, the four leave their tiles
  // for their seats in the circle, and the desk fades to show the residence around them.
  function drawCall(p) {
    var k = 1 + (ZOOM - 1) * ease(clamp(p / 0.8)), g = ease(clamp((p - 0.1) / 0.55)), i, t, x, y, s;
    var fade = (1 - ease(clamp((p - 0.3) / 0.4))).toFixed(3), tileO = (1 - clamp((p - 0.6) / 0.22)).toFixed(3), micO = (1 - clamp(p / 0.15)).toFixed(3);
    desk.style.transform = "translate3d(" + ((1 - k) * (Z.x - Z.ex)).toFixed(2) + "px," + ((1 - k) * (Z.y - Z.ey)).toFixed(2) + "px,0) scale(" + k.toFixed(4) + ")";
    deskImg.style.opacity = fade; ui.style.opacity = fade;
    for (i = 0; i < T.length; i++) {
      t = T[i];
      // where the tile is seen: from its place on the growing screen to its seat ...
      x = Z.x + k * (t.x - Z.x); y = Z.y + k * (t.y - Z.y);
      x += (t.tx - x) * g; y += (t.ty - y) * g; s = k + (t.s - k) * g;
      // ... and the tile lives inside the scaled desk, so that scale is taken out again
      t.el.style.transform = "translate3d(" + (Z.x + (x - Z.x) / k - t.x).toFixed(2) + "px," + (Z.y + (y - Z.y) / k - t.y).toFixed(2) + "px,0) scale(" + (s / k).toFixed(4) + ")";
      t.el.style.opacity = tileO;
      mics[i].style.opacity = micO;
    }
    names[0].style.opacity = (1 - clamp(p / 0.3)).toFixed(3);
    // the residence waits under the call, in place; its name comes once the room is there
    if (park[1] !== 0) { park[1] = 0; pics[1].style.visibility = "visible"; }
    places[1].style.transform = "translate3d(0,0,0)";
    plates[1].style.transform = "translate3d(0,0,0) scale(1)";
    names[1].style.opacity = clamp((p - 0.68) / 0.25).toFixed(3);
  }

  function draw(p) {
    if (p === drawn) return;
    drawn = p;
    var i, d, s, q, first = p < 1;
    if (first) {
      drawCall(p);
      if (call !== 1) { call = 1; pics[0].style.visibility = "visible"; }
    } else if (call !== 0) {
      // past the first stop: leave it in its end state and hide its picture
      drawCall(1);
      call = 0; pics[0].style.visibility = "hidden";
    }
    // the places: each slides across the frame; its picture moves a little slower than its edge
    for (i = first ? 2 : 1; i < N; i++) {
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
    // the circle: appears where the four arrive, then leans a little into each move
    var o = ease(clamp((p - 0.5) / 0.3)), m = p > 1 ? Math.sin(Math.PI * (p - Math.floor(p))) : 0;
    circle.style.opacity = o.toFixed(3);
    circle.style.transform = "translate3d(" + (dir * m * 1.3).toFixed(2) + "%," + ((1 - o) * 2.5 - m * 1.4).toFixed(2) + "%,0) scale(" + (0.97 + 0.03 * o - 0.012 * m).toFixed(4) + ")";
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
