// AF-028 design 2: the scroll story. Sets --p (0..1) on the chapter in view, shows that chapter's
// text beats in turn, and moves the sky (--sky on <html>) between chapters. Only transform and
// opacity change per frame. The pinned staging is switched on by the inline script in the page
// (class "pin"); it is switched off here when a chapter's text would not fit the screen.
(function () {
  "use strict";
  var doc = document.documentElement;
  window.__d2 = 1;
  var scenes = [].slice.call(document.querySelectorAll(".scene"));
  if (!scenes.length) return;
  var wanted = doc.classList.contains("pin");
  var skyEls = [].slice.call(document.querySelectorAll("[data-sky]"));
  var stops = {};
  document.querySelectorAll(".stops a").forEach(function (a) { stops[a.getAttribute("href").slice(1)] = a; });
  var marks = Object.keys(stops).map(function (id) { return document.getElementById(id); }).filter(Boolean);
  var vh = 0, S = [], K = [], M = [], raf = 0, skyCur = -1, stopCur = "";

  function clamp(x) { return x < 0 ? 0 : x > 1 ? 1 : x; }

  // Every chapter's text must fit its stage; otherwise this screen gets the plain page.
  function fits() {
    var hdr = (document.querySelector(".hdr") || {}).offsetHeight || 0;
    return scenes.every(function (el) {
      var st = el.querySelector(".stage"), cp = el.querySelector(".copy");
      if (!st || !cp) return true;
      var a = st.getBoundingClientRect(), c = cp.getBoundingClientRect();
      var pb = parseFloat(getComputedStyle(st).paddingBottom) || 0, art = el.querySelector(".art");
      // the drawing may give up room to the text, but not below a size where it still reads
      if (art && art.offsetHeight < 120) return false;
      return c.bottom <= a.bottom - pb + 4 && c.top >= a.top + hdr - 6 && cp.scrollWidth <= cp.clientWidth + 2;
    });
  }

  function build() {
    if (wanted) {
      doc.classList.add("pin");
      scenes.forEach(function (el) { el.style.removeProperty("--p"); });
      if (!fits()) doc.classList.remove("pin");
    }
    var on = doc.classList.contains("pin");
    var y0 = window.scrollY;
    if (!on) {
      scenes.forEach(function (el) {
        el.style.removeProperty("--p");
        el.querySelectorAll(".beat").forEach(function (b) { b.style.opacity = ""; b.style.transform = ""; b.classList.remove("on"); });
      });
      doc.style.removeProperty("--sky");
      doc.classList.remove("is-day");
      S = [];
      return;
    }
    vh = scenes[0].querySelector(".stage").offsetHeight || window.innerHeight;
    S = scenes.map(function (el) {
      var r = el.getBoundingClientRect(), range = Math.max(1, r.height - vh);
      return {
        el: el, top: r.top + y0, h: r.height, range: range, fade: Math.min(0.12, 0.2 * vh / range), p: -1, cur: -1, vis: false,
        beats: [].map.call(el.querySelectorAll(".beat"), function (b) { return { el: b, a: +b.getAttribute("data-a"), b: +b.getAttribute("data-b"), o: -1 }; })
      };
    });
    K = skyEls.map(function (el) { return { top: el.getBoundingClientRect().top + y0, sky: +el.getAttribute("data-sky") }; });
    M = marks.map(function (el) { return { id: el.id, top: el.getBoundingClientRect().top + y0 }; });
    skyCur = -1;
  }

  function beats(s) {
    var p = s.p, f = s.fade;
    for (var i = 0; i < s.beats.length; i++) {
      var b = s.beats[i];
      var fin = b.a <= 0 ? 1 : clamp((p - b.a) / f), fout = b.b >= 1 ? 1 : clamp((b.b - p) / f);
      var o = Math.min(fin, fout);
      if (o === b.o) continue;
      b.o = o;
      b.el.style.opacity = o.toFixed(3);
      b.el.style.transform = "translate3d(0," + ((1 - fin) * 26 - (1 - fout) * 26).toFixed(1) + "px,0)";
      b.el.classList.toggle("on", o > 0.5);
    }
  }

  function frame() {
    raf = 0;
    if (!S.length) return;
    var y = window.scrollY, more = false, i;
    for (i = 0; i < S.length; i++) {
      var s = S[i], vis = y + vh * 1.1 >= s.top && y <= s.top + s.h;
      if (!vis) { s.vis = false; continue; }
      var t = clamp((y - s.top) / s.range);
      if (!s.vis || s.cur < 0) { s.cur = t; s.vis = true; }           // just came into view: no catching up
      else if (s.cur !== t) { s.cur += (t - s.cur) * 0.22; if (Math.abs(t - s.cur) < 0.0008) s.cur = t; else more = true; }
      if (s.cur !== s.p) { s.p = s.cur; s.el.style.setProperty("--p", s.p.toFixed(4)); beats(s); }
    }
    // sky: steady within a chapter, changes while the next chapter comes in
    var k = 0;
    for (i = 0; i < K.length; i++) if (K[i].top <= y + 1) k = i;
    var v = K[k].sky, n = K[k + 1];
    if (n) { var h = clamp((1 - (n.top - y) / vh - 0.1) / 0.5); v += (n.sky - v) * h * h * (3 - 2 * h); }
    if (Math.abs(v - skyCur) > 0.002) { skyCur = v; doc.style.setProperty("--sky", v.toFixed(3)); doc.classList.toggle("is-day", v > 0.62); }
    // journey stops
    var cur = "";
    for (i = 0; i < M.length; i++) if (M[i].top <= y + vh * 0.5) cur = M[i].id;
    if (cur !== stopCur) {
      if (stops[stopCur]) stops[stopCur].removeAttribute("aria-current");
      if (stops[cur]) stops[cur].setAttribute("aria-current", "true");
      stopCur = cur;
    }
    if (more) request();
  }
  function request() { if (!raf) raf = requestAnimationFrame(frame); }

  // where to scroll so that an element inside a pinned chapter is on screen
  function posOf(el) {
    if (!S.length) return null;
    var sc = el.closest(".scene");
    if (!sc) return null;
    var s = S[scenes.indexOf(sc)], b = el.closest(".beat"), a = b ? +b.getAttribute("data-a") : 0;
    return a > 0 ? s.top + (a + s.fade * 1.15) * s.range : s.top;
  }
  document.addEventListener("click", function (ev) {
    var a = ev.target.closest && ev.target.closest('a[href^="#"]');
    if (!a) return;
    var id = a.getAttribute("href").slice(1), el = id && document.getElementById(id);
    var y = el ? posOf(el) : null;
    if (y == null) return;
    ev.preventDefault();
    window.scrollTo({ top: y, behavior: "smooth" });
    if (history.replaceState) history.replaceState(null, "", "#" + id);
  });
  // a focused link inside a hidden beat brings its beat on screen
  // (after the browser's own scroll-into-view, which would otherwise win and leave the beat hidden)
  document.addEventListener("focusin", function (ev) {
    var b = ev.target.closest && ev.target.closest(".beat");
    if (!b) return;
    setTimeout(function () {
      var sc = b.closest(".scene"), s = sc && S[scenes.indexOf(sc)];
      if (!s) return;
      var p = (window.scrollY - s.top) / s.range, a = +b.getAttribute("data-a"), z = +b.getAttribute("data-b");
      if ((a <= 0 ? p >= 0 : p >= a + s.fade) && (z >= 1 ? p <= 1 : p <= z - s.fade)) return;
      window.scrollTo(0, posOf(b));
    }, 0);
  });

  var resizeTimer = 0, lastW = window.innerWidth;
  function rebuild() { build(); request(); }
  window.addEventListener("scroll", request, { passive: true });
  window.addEventListener("resize", function () {
    // phones fire resize when the address bar hides: only a width change needs new measurements
    if (window.innerWidth === lastW && S.length) { request(); return; }
    lastW = window.innerWidth;
    clearTimeout(resizeTimer); resizeTimer = setTimeout(rebuild, 150);
  });
  window.addEventListener("load", rebuild);
  if (document.fonts && document.fonts.ready) document.fonts.ready.then(rebuild);
  build();
  if (location.hash.length > 1) {
    var target = document.getElementById(location.hash.slice(1)), y0 = target ? posOf(target) : null;
    if (y0 != null) window.scrollTo(0, y0);
  }
  frame();
})();
