import { expect, test } from "bun:test";
import { arabicLessons } from "../catalog/content/ar/index.ts";
import { CHAPTERS, STEPS } from "../catalog/path.ts";
import { chapterCopy, lessonFor, stepTitle } from "../web/src/v3/lesson.ts";
import { renderMarkdownToHtml } from "../web/src/v3/markdown.ts";

test("every journey title and chapter question has Arabic copy", () => {
  for (const chapter of CHAPTERS) {
    const { title, question } = chapterCopy(chapter, "ar");
    expect(title).toMatch(/\p{Script=Arabic}/u);
    expect(question).toMatch(/\p{Script=Arabic}/u);
  }
  for (const step of STEPS) {
    expect(stepTitle(step, "ar")).toMatch(/\p{Script=Arabic}/u);
    expect(stepTitle(step, "en")).toBe(step.title);
  }
});

test("Arabic lessons retain check identities, confirmation IDs and English originals", () => {
  for (const [id, copy] of Object.entries(arabicLessons)) {
    const source = lessonFor(id, "en").content!;
    const original = structuredClone(source);
    const { lang, content } = lessonFor(id, "ar");
    expect(lang).toBe("ar");
    expect(content!.failureHints).toHaveLength(source.failureHints.length);
    if (source.dataLabGuidance) expect(copy.dataLabGuidance).toMatch(/\p{Script=Arabic}/u);
    expect(content!.markdown).toMatch(/\p{Script=Arabic}/u);
    expect(content!.optionalDataLab.map(r => r.actionId)).toEqual(source.optionalDataLab.map(r => r.actionId));
    for (const ref of content!.optionalDataLab) expect(ref.label).toMatch(/\p{Script=Arabic}/u);
    expect(Object.keys(copy.checks).sort()).toEqual(source.checks.map(c => c.id).sort());
    expect(Object.keys(copy.confirmations).sort()).toEqual(source.confirmations.map(c => c.id).sort());
    expect(content!.checks.map(c => c.verifierId)).toEqual(source.checks.map(c => c.verifierId));
    expect(lessonFor(id, "en").content).toEqual(original);
  }
  const html = renderMarkdownToHtml(lessonFor("act01-s01", "ar").content!.markdown!);
  expect(html).toContain('href="/chapters/1/act01-s02"');
  expect(html).toContain("<details");
  expect(html).toContain("ماذا ستفعل");
  expect(Object.keys(arabicLessons).sort()).toEqual(STEPS.map(step => step.id).sort());
});

test("Arabic walkthroughs preserve link destinations, callout types and command bodies", () => {
  function anchors(markdown: string) {
    return {
      links: markdown.match(/\]\([^)]+\)/g) ?? [],
      callouts: markdown.match(/^::: \w+/gm) ?? [],
      examples: Array.from(markdown.matchAll(/^```[^\n]*\n([\s\S]*?)^```/gm), match => match[1]),
    };
  }
  for (const [id, copy] of Object.entries(arabicLessons)) {
    expect(anchors(copy.markdown)).toEqual(anchors(lessonFor(id, "en").content!.markdown!));
  }
});

test("Arabic lessons include localized guidance for every check and shortcut", () => {
  const arabic = /\p{Script=Arabic}/u;
  for (const id of Object.keys(arabicLessons)) {
    const lesson = lessonFor(id, "ar").content!;
    for (const check of lesson.checks) {
      expect(check.label).toMatch(arabic);
      expect(check.description).toMatch(arabic);
      expect(check.expected).toMatch(arabic);
    }
    for (const item of lesson.confirmations) expect(item.label).toMatch(arabic);
    for (const hint of lesson.failureHints) {
      expect(hint.symptom).toMatch(arabic);
      expect(hint.fix).toMatch(arabic);
    }
    if (lesson.optionalDataLab.length) expect(lesson.dataLabGuidance).toMatch(arabic);
    for (const ref of lesson.optionalDataLab) expect(ref.note).toMatch(arabic);
  }
});
