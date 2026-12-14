// AF-028 previews: phone menu, support button (AF-026) and silent clips. Shared by /1, /2 and /3.
(function () {
  "use strict";
  var doc = document.documentElement;
  var reduce = matchMedia("(prefers-reduced-motion: reduce)").matches;

  // ---- phone menu (a <dialog> panel) ----
  var d = document.getElementById("menu-panel"), b = document.querySelector(".burger");
  if (d && b && typeof d.showModal === "function") {
    doc.classList.add("has-panel");
    b.addEventListener("click", function () { d.showModal(); b.setAttribute("aria-expanded", "true"); });
    d.querySelector(".pm-close").addEventListener("click", function () { d.close(); });
    d.addEventListener("close", function () { b.setAttribute("aria-expanded", "false"); });
    // a tap outside the panel lands on the dialog itself (its backdrop); a chosen link closes it
    d.addEventListener("click", function (ev) { if (ev.target === d || ev.target.closest("a")) d.close(); });
    d.addEventListener("keydown", function (ev) {
      if (ev.key !== "Tab") return;
      var f = d.querySelectorAll("a[href], button"), first = f[0], last = f[f.length - 1];
      if (ev.shiftKey && document.activeElement === first) { ev.preventDefault(); last.focus(); }
      else if (!ev.shiftKey && document.activeElement === last) { ev.preventDefault(); first.focus(); }
    });
  }

  // ---- support contact (AF-026): one source for the contact entries and the floating button ----
  var fab = document.getElementById("support");
  if (fab && window.fetch) {
    fetch("/api/support-contact", { headers: { accept: "application/json" } })
      .then(function (r) { return r.ok ? r.json() : null; })
      .then(function (c) {
        if (!c) return;
        var href = {
          whatsapp: c.whatsapp && /^[0-9]{8,15}$/.test(c.whatsapp) ? "https://wa.me/" + c.whatsapp : null,
          email: c.email && c.email.indexOf("@") > 0 ? "mailto:" + c.email : null
        };
        var shown = { whatsapp: c.whatsapp ? "+" + c.whatsapp : "", email: c.email || "" };
        document.querySelectorAll("[data-support]").forEach(function (card) {
          var k = card.getAttribute("data-support");
          if (!href[k]) return;
          var a = document.createElement("a");
          a.className = card.getAttribute("data-cls") || "c-card"; a.href = href[k];
          if (k === "whatsapp") { a.target = "_blank"; a.rel = "noopener noreferrer"; }
          a.appendChild(card.querySelector(".c-ico")); a.appendChild(card.querySelector(".c-title"));
          var v = document.createElement("span"); v.className = "c-value"; v.dir = "ltr"; v.textContent = shown[k];
          a.appendChild(v); card.replaceWith(a);
        });
        var any = false;
        fab.querySelectorAll(".fab-link").forEach(function (l) {
          var k = l.getAttribute("data-kind");
          if (!href[k]) return;
          l.href = href[k]; l.hidden = false; any = true;
          if (k === "email") l.querySelector("small").textContent = c.email;
        });
        if (!any) return;
        fab.hidden = false;
        var btn = fab.querySelector(".fab-btn"), card = document.getElementById("support-card");
        function setOpen(o) {
          card.hidden = !o; btn.setAttribute("aria-expanded", String(o));
          btn.setAttribute("aria-label", btn.getAttribute(o ? "data-close" : "data-open"));
          fab.classList.toggle("is-open", o);
        }
        btn.addEventListener("click", function () { setOpen(card.hidden); });
        document.addEventListener("keydown", function (ev) { if (ev.key === "Escape" && !card.hidden) { setOpen(false); btn.focus(); } });
        document.addEventListener("pointerdown", function (ev) { if (!card.hidden && !fab.contains(ev.target)) setOpen(false); });
      })
      .catch(function () {});
  }

  // ---- silent clips: play only while on screen, pause button, nothing autoplays with reduced motion ----
  var small = matchMedia("(max-width: 700px)").matches;
  document.querySelectorAll("[data-film]").forEach(function (box) {
    var v = box.querySelector("video"), btn = box.querySelector(".film-btn");
    if (!v || !btn || !v.canPlayType || !v.canPlayType("video/mp4")) return;
    var want = !reduce, seen = false, loaded = false;
    btn.hidden = false;
    function load() {
      if (loaded) return;
      loaded = true;
      v.src = (small && v.getAttribute("data-src-sm")) || v.getAttribute("data-src");
    }
    function label() {
      var on = !v.paused;
      box.classList.toggle("is-playing", on);
      btn.setAttribute("aria-label", btn.getAttribute(on ? "data-pause" : "data-play"));
    }
    function play() { load(); var p = v.play(); if (p && p.catch) p.catch(function () {}); }
    v.addEventListener("playing", function () { box.classList.add("has-frames"); label(); });
    v.addEventListener("pause", label);
    btn.addEventListener("click", function () {
      if (v.paused) { want = true; play(); } else { want = false; v.pause(); }
    });
    if ("IntersectionObserver" in window) {
      new IntersectionObserver(function (es) {
        seen = es[0].isIntersecting;
        if (seen && want) play(); else if (!seen && !v.paused) v.pause();
      }, { rootMargin: "120px" }).observe(box);
    } else if (want) play();
  });
})();
