// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-042: the help videos logic: normaliser, search, grouping, tabs, next
// video, the «شرح بالفيديو» ordering, lengths, links and the frame address.

import { describe, expect, it } from "vitest";
import { matchesQuery, normalizeArabic } from "../lib/arabicSearch";
import { embedUrl, parseVideoId, watchUrl } from "../lib/youtubeId";
import { hv } from "../test/helpVideosFixture";
import {
  audienceTabs,
  formatDuration,
  groupVideos,
  nextVideo,
  parseDuration,
  searchVideos,
  videosForScreen,
  videoTitle,
} from "./helpVideos";

describe("normalizeArabic", () => {
  it("drops diacritics and tatweel", () => {
    expect(normalizeArabic("المُقرَّر")).toBe("المقرر");
    expect(normalizeArabic("حلقـــتكِ")).toBe("حلقتك");
  });
  it("unifies alef forms, ى/ي, ة/ه, ؤ and ئ", () => {
    expect(normalizeArabic("أإآٱ")).toBe("اااا");
    expect(normalizeArabic("مستوى")).toBe("مستوي");
    expect(normalizeArabic("الحلقة")).toBe("الحلقه");
    expect(normalizeArabic("مؤشر قائمة")).toBe("موشر قايمه");
  });
  it("turns Arabic-Indic and Persian digits Latin and lowers Latin", () => {
    expect(normalizeArabic("الحلقة ١٢ و۳ Google")).toBe("الحلقه 12 و3 google");
  });
  it("matches every query word somewhere", () => {
    expect(matchesQuery("إنشاء المُقرَّر السنوي ونشره", "المقرر")).toBe(true);
    expect(matchesQuery("إنشاء المُقرَّر السنوي ونشره", "انشاء السنوي")).toBe(true);
    expect(matchesQuery("إنشاء المُقرَّر السنوي ونشره", "الحضور")).toBe(false);
    expect(matchesQuery("anything", "  ")).toBe(true);
  });
});

describe("parseVideoId and the frame", () => {
  const ID = "AAAAAAAAAA1";
  it("reduces watch, share, Shorts, embed and live links to the ID", () => {
    for (const link of [
      ID,
      `https://www.youtube.com/watch?v=${ID}&t=4`,
      `https://youtu.be/${ID}?si=x`,
      `youtu.be/${ID}`,
      `https://www.youtube.com/shorts/${ID}`,
      `https://m.youtube.com/watch?v=${ID}`,
      `https://www.youtube-nocookie.com/embed/${ID}`,
      `https://youtube.com/live/${ID}`,
    ]) {
      expect(parseVideoId(link), link).toBe(ID);
    }
    for (const bad of ["", "abc", `https://vimeo.com/${ID}`, "https://www.youtube.com/watch?v=short"]) {
      expect(parseVideoId(bad), bad).toBeNull();
    }
  });

  it("builds the privacy-enhanced frame with Arabic subtitles on, for any page language", () => {
    const url = new URL(embedUrl({ videoId: ID, language: "ar", origin: "https://afifa.om" }));
    expect(url.host).toBe("www.youtube-nocookie.com");
    expect(url.pathname).toBe(`/embed/${ID}`);
    const p = Object.fromEntries(url.searchParams);
    expect(p).toMatchObject({
      cc_load_policy: "1",
      cc_lang_pref: "ar",
      hl: "ar",
      rel: "0",
      playsinline: "1",
      enablejsapi: "1",
      origin: "https://afifa.om",
      autoplay: "1",
    });
    expect(p.start).toBeUndefined();
    const en = new URL(embedUrl({ videoId: ID, language: "en-GB", origin: "http://localhost:8080", start: 65.7 }));
    expect(en.searchParams.get("hl")).toBe("en");
    expect(en.searchParams.get("cc_lang_pref")).toBe("ar");
    expect(en.searchParams.get("start")).toBe("65");
    expect(en.searchParams.get("origin")).toBe("http://localhost:8080");
    expect(watchUrl(ID, 30)).toBe(`https://www.youtube.com/watch?v=${ID}&t=30s`);
  });
});

describe("lengths", () => {
  it("formats m:ss, with Arabic-Indic digits in Arabic", () => {
    expect(formatDuration(88, "en")).toBe("1:28");
    expect(formatDuration(88, "ar")).toBe("١:٢٨");
    expect(formatDuration(5, "en")).toBe("0:05");
  });
  it("parses m:ss and plain seconds, Arabic digits too", () => {
    expect(parseDuration("1:28")).toBe(88);
    expect(parseDuration("١:٠٥")).toBe(65);
    expect(parseDuration("90")).toBe(90);
    expect(parseDuration("1:75")).toBeNull();
    expect(parseDuration("x")).toBeNull();
  });
});

describe("grouping, tabs and search", () => {
  const list = [
    hv({ code: "ST03", group_key: "series", sort_order: 10, keywords: "اختيار، حلقة" }),
    hv({ code: "ST02", group_key: "start", sort_order: 20, title_ar: "اسمكِ الرباعي وملفكِ" }),
    hv({ code: "ST04", group_key: "start", sort_order: 30 }),
    hv({ code: "T10", audience: "teacher", group_key: "attendance", keywords: "غياب، متأخرة، اعتماد، كشف", title_ar: "الحضور: المراجعة والاعتماد" }),
    hv({ code: "T02", audience: "teacher", group_key: "start", summary_ar: "جولة في المنصة" }),
    hv({ code: "X01", group_key: "mystery" }),
  ];

  it("groups one audience in page order, empty groups left out, unknown groups last", () => {
    const students = list.filter((v) => v.audience === "student");
    const groups = groupVideos(students);
    expect(groups.map((g) => g.group)).toEqual(["start", "series", "mystery"]);
    expect(groups[0]!.items.map((v) => v.code)).toEqual(["ST02", "ST04"]);
  });

  it("offers tabs for the audiences present, her own (highest) first", () => {
    expect(audienceTabs(list)).toEqual(["teacher", "student"]);
    expect(audienceTabs(list.filter((v) => v.audience === "student"))).toEqual(["student"]);
  });

  it("searches title, keywords and summary across audiences, ignoring diacritics", () => {
    expect(searchVideos(list, "كشف").map((v) => v.code)).toEqual(["T10"]);
    expect(searchVideos(list, "اسمك الرباعي").map((v) => v.code)).toEqual(["ST02"]);
    expect(searchVideos(list, "جوله").map((v) => v.code)).toEqual(["T02"]);
    expect(searchVideos(list, "Video ST03").map((v) => v.code)).toEqual(["ST03"]);
    expect(searchVideos(list, "لا شيء هنا")).toEqual([]);
  });

  it("picks the next video of the same group and audience", () => {
    expect(nextVideo(list, list[1]!)?.code).toBe("ST04");
    expect(nextVideo(list, list[2]!)).toBeNull();
    expect(nextVideo(list, list[4]!)).toBeNull();
  });

  it("falls back to the Arabic title in English when there is no English one", () => {
    expect(videoTitle({ title_ar: "عنوان", title_en: null }, "en")).toBe("عنوان");
    expect(videoTitle({ title_ar: "عنوان", title_en: "Title" }, "en")).toBe("Title");
    expect(videoTitle({ title_ar: "عنوان", title_en: "Title" }, "ar")).toBe("عنوان");
  });
});

describe("videosForScreen («شرح بالفيديو»)", () => {
  const list = [
    hv({ code: "ST04", screens: [{ key: "home", start: 0, order: 10 }] }),
    hv({ code: "ST03", screens: [{ key: "home", start: 12, order: 20 }] }),
    hv({ code: "T02", audience: "teacher", screens: [{ key: "home", start: 12, order: 10 }] }),
    hv({ code: "T06", audience: "teacher", sort_order: 5, screens: [{ key: "home", start: 0, order: 30 }] }),
    hv({ code: "T11", audience: "teacher", screens: [{ key: "session#change-request", start: 30, order: 10 }] }),
  ];

  it("is empty when no video explains the screen", () => {
    expect(videosForScreen(list, "users", "teacher")).toEqual([]);
  });

  it("returns the single match with its start second", () => {
    expect(videosForScreen(list, "session#change-request", "teacher")).toEqual([{ video: list[4], start: 30 }]);
  });

  it("orders her own role first, then the mapping order, then the series order", () => {
    expect(videosForScreen(list, "home", "teacher").map((m) => m.video.code)).toEqual(["T02", "T06", "ST04", "ST03"]);
    expect(videosForScreen(list, "home", "student").map((m) => m.video.code)).toEqual(["ST04", "ST03", "T02", "T06"]);
  });

  it("is built only from what the server sent: a student's list holds no teacher row", () => {
    const studentList = list.filter((v) => v.audience === "student");
    expect(videosForScreen(studentList, "session#change-request", "student")).toEqual([]);
  });
});
