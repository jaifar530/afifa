/* AF-058: consent-first Google Analytics for the static pages (home, privacy, terms, intro).
 *
 * Nothing is loaded from Google until the visitor taps «أوافق» / "Accept" on the banner.
 * Google Consent Mode v2: everything is denied by default; analytics_storage becomes granted
 * only with consent; ad_storage, ad_user_data and ad_personalization are never granted.
 * The choice is kept in localStorage under KEY, the same key the app (frontend/src/lib/analytics.ts)
 * reads, so a visitor answers once for the whole site. Any element with data-consent-open opens
 * the banner again (footer link, privacy page); window.afifaConsent.open() does the same.
 * Withdrawing stops sending at once and deletes the _ga cookies.
 * Measurement ID G-0RGC3KVKYB is public by nature (it is in every page that uses GA).
 */
(function () {
  "use strict";
  var ID = "G-0RGC3KVKYB";
  var KEY = "afifa_analytics_consent";
  var w = window;
  var d = document;
  // Only on afifa.om (local stacks, the recording clone and copies stay silent and show no banner).
  // A tester on another host sets localStorage afifa_analytics_test = "1" first.
  var allowed = /^(www\.)?afifa\.om$/.test(location.hostname);
  try {
    allowed = allowed || w.localStorage.getItem("afifa_analytics_test") === "1";
  } catch (_) {}
  if (!allowed) return;
  var ar = (d.documentElement.getAttribute("lang") || "ar").slice(0, 2).toLowerCase() !== "en";
  var T = ar
    ? {
        label: "إحصاءات الزيارة",
        title: "إحصاءات الزيارة",
        text: "نودّ استخدام Google Analytics لنعرف كيف تُستخدم عفيفة فنحسّنها. لا يعمل إلا إذا وافقتِ، ولا إعلانات، ولا نرسل اسمكِ ولا بريدكِ.",
        more: "التفاصيل في سياسة الخصوصية",
        yes: "أوافق",
        no: "لا أوافق",
        now: { granted: "اختياركِ الحالي: موافقة.", denied: "اختياركِ الحالي: لا موافقة." }
      }
    : {
        label: "Visit statistics",
        title: "Visit statistics",
        text: "We would like to use Google Analytics to learn how Afifa is used and improve it. It runs only if you agree. No ads, and we never send your name or e-mail.",
        more: "Details in the privacy policy",
        yes: "Accept",
        no: "Decline",
        now: { granted: "Your current choice: accepted.", denied: "Your current choice: declined." }
      };

  w.dataLayer = w.dataLayer || [];
  function gtag() {
    w.dataLayer.push(arguments);
  }
  gtag("consent", "default", {
    ad_storage: "denied",
    ad_user_data: "denied",
    ad_personalization: "denied",
    analytics_storage: "denied",
    functionality_storage: "denied",
    personalization_storage: "denied",
    security_storage: "denied"
  });
  gtag("set", "ads_data_redaction", true);

  function read() {
    try {
      var v = w.localStorage.getItem(KEY);
      return v === "granted" || v === "denied" ? v : null;
    } catch (_) {
      return null;
    }
  }
  function write(v) {
    try {
      w.localStorage.setItem(KEY, v);
    } catch (_) {}
  }

  /** The page address without its query and hash, except the three utm_ campaign keys. */
  function pageLocation() {
    var keep = [];
    try {
      var q = new URLSearchParams(location.search);
      ["utm_source", "utm_medium", "utm_campaign"].forEach(function (k) {
        var v = q.get(k);
        if (v) keep.push(k + "=" + encodeURIComponent(v));
      });
    } catch (_) {}
    return location.origin + location.pathname + (keep.length ? "?" + keep.join("&") : "");
  }
  /** Only the origin of another site, and only the path of our own. */
  function pageReferrer() {
    try {
      if (!d.referrer) return "";
      var r = new URL(d.referrer);
      return r.origin === location.origin ? r.origin + r.pathname : r.origin + "/";
    } catch (_) {
      return "";
    }
  }

  function clearCookies() {
    var host = location.hostname;
    var parts = host.split(".");
    var domains = ["", host, "." + host];
    if (parts.length > 2) domains.push("." + parts.slice(-2).join("."));
    d.cookie.split(";").forEach(function (c) {
      var name = c.split("=")[0].trim();
      if (!/^_ga/.test(name)) return;
      domains.forEach(function (dom) {
        d.cookie = name + "=; expires=Thu, 01 Jan 1970 00:00:00 GMT; path=/" + (dom ? "; domain=" + dom : "");
      });
    });
  }

  var loaded = false;
  function start() {
    w["ga-disable-" + ID] = false;
    gtag("consent", "update", { analytics_storage: "granted" });
    if (loaded) return;
    loaded = true;
    var page = { page_location: pageLocation(), page_referrer: pageReferrer(), page_title: d.title };
    // Set globally, not only in config: the Google tag's own first page view ignores the config
    // values and would send the raw address (query included). Our page_view below replaces it.
    gtag("set", {
      send_page_view: false,
      allow_google_signals: false,
      allow_ad_personalization_signals: false,
      page_location: page.page_location,
      page_referrer: page.page_referrer,
      page_title: page.page_title
    });
    gtag("js", new Date());
    gtag("config", ID, {
      send_page_view: false,
      allow_google_signals: false,
      allow_ad_personalization_signals: false
    });
    gtag("event", "page_view", page);
    var s = d.createElement("script");
    s.async = true;
    s.src = "https://www.googletagmanager.com/gtag/js?id=" + ID;
    d.head.appendChild(s);
  }
  function stop() {
    w["ga-disable-" + ID] = true;
    if (loaded) gtag("consent", "update", { analytics_storage: "denied" });
    clearCookies();
  }
  function apply(v) {
    if (v === "granted") start();
    else stop();
  }

  var box = null;
  var nowLine = null;
  function build() {
    box = d.createElement("section");
    box.className = "afc";
    box.setAttribute("aria-label", T.label);
    box.setAttribute("lang", ar ? "ar" : "en");
    box.setAttribute("dir", ar ? "rtl" : "ltr");
    box.hidden = true;
    box.innerHTML =
      '<p class="afc-t"></p><p class="afc-x"><span></span> <a href="/privacy#analytics' + (ar ? "" : "-en") + '"></a></p>' +
      '<p class="afc-now" hidden></p>' +
      '<div class="afc-b"><button type="button" class="afc-yes" data-v="granted"></button>' +
      '<button type="button" class="afc-no" data-v="denied"></button></div>';
    box.querySelector(".afc-t").textContent = T.title;
    box.querySelector(".afc-x span").textContent = T.text;
    box.querySelector(".afc-x a").textContent = T.more;
    box.querySelector(".afc-yes").textContent = T.yes;
    box.querySelector(".afc-no").textContent = T.no;
    nowLine = box.querySelector(".afc-now");
    box.addEventListener("click", function (ev) {
      var b = ev.target.closest ? ev.target.closest("button[data-v]") : null;
      if (!b) return;
      var v = b.getAttribute("data-v");
      write(v);
      apply(v);
      hide();
    });
    box.addEventListener("keydown", function (ev) {
      if (ev.key === "Escape" && read()) hide();
    });
    d.body.appendChild(box);
  }
  function show(focus) {
    if (!box) build();
    var v = read();
    nowLine.hidden = !v;
    if (v) nowLine.textContent = T.now[v];
    box.hidden = false;
    d.documentElement.classList.add("afc-open");
    if (focus) box.querySelector(v === "granted" ? ".afc-no" : ".afc-yes").focus();
  }
  function hide() {
    if (box) box.hidden = true;
    d.documentElement.classList.remove("afc-open");
  }

  w.afifaConsent = {
    open: function () {
      show(true);
    },
    get: read
  };

  d.addEventListener("click", function (ev) {
    var a = ev.target.closest ? ev.target.closest("[data-consent-open]") : null;
    if (!a) return;
    ev.preventDefault();
    show(true);
  });
  // A choice made in another tab (or in the app) applies here too.
  w.addEventListener("storage", function (ev) {
    if (ev.key !== KEY) return;
    var v = read();
    if (v) {
      apply(v);
      hide();
    }
  });

  function init() {
    var v = read();
    if (v) apply(v);
    else show(false);
  }
  if (d.readyState === "loading") d.addEventListener("DOMContentLoaded", init);
  else init();
})();
