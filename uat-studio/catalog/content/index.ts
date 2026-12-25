// Authored step content registry (v3.2).
// Chapter 1 and the timeout drill (act09-s02) were authored in WP-04 and migrated to
// per-step Markdown in WP-04P Phase 2. Later writing work packages extend STEP_CONTENT.
// The plan §5 bullets are internal coverage notes and are never rendered.
import { STEPS } from "../path.ts";
import type { StepContent } from "../types.ts";
import { CHAPTER4_CONTENT } from "./chapter4.ts";
import { CHAPTER12_CONTENT } from "./chapter12.ts";
import { CHAPTER13_CONTENT } from "./chapter13.ts";
import { CHAPTER14_CONTENT } from "./chapter14.ts";
import { CHAPTER15_CONTENT } from "./chapter15.ts";
import { CHAPTER11_CONTENT } from "./chapter11.ts";
import { CHAPTER5_CONTENT } from "./chapter5.ts";
import { CHAPTER6_CONTENT } from "./chapter6.ts";
import { CHAPTER7_CONTENT } from "./chapter7.ts";
import { CHAPTER8_CONTENT } from "./chapter8.ts";
import { CHAPTER9_CONTENT } from "./chapter9.ts";
import { CHAPTER10_CONTENT } from "./chapter10.ts";
import { CHAPTER3_CONTENT } from "./chapter3.ts";
import { CHAPTER1_CONTENT } from "./chapter1.ts";
import { ACT03_S02_CONTENT } from "./act03-s02.ts";
import { ACT03_S03_CONTENT } from "./act03-s03.ts";
import { ACT03_S04_CONTENT } from "./act03-s04.ts";
import { ACT16_S04_CONTENT } from "./act16-s04.ts";
import { ACT09_S02_CONTENT } from "./act09-s02.ts";
import act01S01Markdown from "./act01-s01.md" with { type: "text" };
import act01S02Markdown from "./act01-s02.md" with { type: "text" };
import act03S01Markdown from "./act03-s01.md" with { type: "text" };
import act03S02Markdown from "./act03-s02.md" with { type: "text" };
import act07S02Markdown from "./act07-s02.md" with { type: "text" };
import act07S08Markdown from "./act07-s08.md" with { type: "text" };
import act01S03Markdown from "./act01-s03.md" with { type: "text" };
import act03S03Markdown from "./act03-s03.md" with { type: "text" };
import act03S04Markdown from "./act03-s04.md" with { type: "text" };
import act16S04Markdown from "./act16-s04.md" with { type: "text" };
import act02S02Markdown from "./act02-s02.md" with { type: "text" };
import act01S04Markdown from "./act01-s04.md" with { type: "text" };
import act01S05Markdown from "./act01-s05.md" with { type: "text" };
import act12S01Markdown from "./act12-s01.md" with { type: "text" };
import act07S01Markdown from "./act07-s01.md" with { type: "text" };
import act04S01Markdown from "./act04-s01.md" with { type: "text" };
import act04S02Markdown from "./act04-s02.md" with { type: "text" };
import act04S03Markdown from "./act04-s03.md" with { type: "text" };
import act04S04Markdown from "./act04-s04.md" with { type: "text" };
import act07S03Markdown from "./act07-s03.md" with { type: "text" };
import act07S04Markdown from "./act07-s04.md" with { type: "text" };
import act07S05Markdown from "./act07-s05.md" with { type: "text" };
import act07S06Markdown from "./act07-s06.md" with { type: "text" };
import act07S07Markdown from "./act07-s07.md" with { type: "text" };
import act09S02Markdown from "./act09-s02.md" with { type: "text" };
import act09S01Markdown from "./act09-s01.md" with { type: "text" };
import act09S03Markdown from "./act09-s03.md" with { type: "text" };
import act09S04Markdown from "./act09-s04.md" with { type: "text" };
import act07S09Markdown from "./act07-s09.md" with { type: "text" };
import act02S04Markdown from "./act02-s04.md" with { type: "text" };
import act16S03Markdown from "./act16-s03.md" with { type: "text" };
import act10S01Markdown from "./act10-s01.md" with { type: "text" };
import act10S02Markdown from "./act10-s02.md" with { type: "text" };
import act10S03Markdown from "./act10-s03.md" with { type: "text" };
import act10S04Markdown from "./act10-s04.md" with { type: "text" };
import act10S05Markdown from "./act10-s05.md" with { type: "text" };
import act16S06Markdown from "./act16-s06.md" with { type: "text" };
import act07S10Markdown from "./act07-s10.md" with { type: "text" };
import act16S02Markdown from "./act16-s02.md" with { type: "text" };
import act11S01Markdown from "./act11-s01.md" with { type: "text" };
import act11S02Markdown from "./act11-s02.md" with { type: "text" };
import act11S03Markdown from "./act11-s03.md" with { type: "text" };
import act11S04Markdown from "./act11-s04.md" with { type: "text" };
import act02S01Markdown from "./act02-s01.md" with { type: "text" };
import act02S03Markdown from "./act02-s03.md" with { type: "text" };
import act16S01Markdown from "./act16-s01.md" with { type: "text" };
import act12S02Markdown from "./act12-s02.md" with { type: "text" };
import act12S03Markdown from "./act12-s03.md" with { type: "text" };
import act12S04Markdown from "./act12-s04.md" with { type: "text" };
import act14S01Markdown from "./act14-s01.md" with { type: "text" };
import act13S01Markdown from "./act13-s01.md" with { type: "text" };
import act13S02Markdown from "./act13-s02.md" with { type: "text" };
import act13S03Markdown from "./act13-s03.md" with { type: "text" };
import act13S04Markdown from "./act13-s04.md" with { type: "text" };
import act14S02Markdown from "./act14-s02.md" with { type: "text" };
import act14S03Markdown from "./act14-s03.md" with { type: "text" };
import act14S04Markdown from "./act14-s04.md" with { type: "text" };
import act15S01Markdown from "./act15-s01.md" with { type: "text" };
import act15S02Markdown from "./act15-s02.md" with { type: "text" };
import act15S03Markdown from "./act15-s03.md" with { type: "text" };
import act15S04Markdown from "./act15-s04.md" with { type: "text" };
import act15S05Markdown from "./act15-s05.md" with { type: "text" };
import act16S07Markdown from "./act16-s07.md" with { type: "text" };
import act18S04Markdown from "./act18-s04.md" with { type: "text" };
import act17S01Markdown from "./act17-s01.md" with { type: "text" };
import act17S02Markdown from "./act17-s02.md" with { type: "text" };
import act17S03Markdown from "./act17-s03.md" with { type: "text" };
import act17S04Markdown from "./act17-s04.md" with { type: "text" };
import act17S05Markdown from "./act17-s05.md" with { type: "text" };
import act18S01Markdown from "./act18-s01.md" with { type: "text" };
import act18S02Markdown from "./act18-s02.md" with { type: "text" };
import act18S03Markdown from "./act18-s03.md" with { type: "text" };
import act18S05Markdown from "./act18-s05.md" with { type: "text" };
import act06S04Markdown from "./act06-s04.md" with { type: "text" };
import act06S01Markdown from "./act06-s01.md" with { type: "text" };
import act05S04Markdown from "./act05-s04.md" with { type: "text" };
import act05S03Markdown from "./act05-s03.md" with { type: "text" };
import act05S02Markdown from "./act05-s02.md" with { type: "text" };
import act05S01Markdown from "./act05-s01.md" with { type: "text" };
import act08S01Markdown from "./act08-s01.md" with { type: "text" };
import act08S02Markdown from "./act08-s02.md" with { type: "text" };
import act08S03Markdown from "./act08-s03.md" with { type: "text" };
import act08S04Markdown from "./act08-s04.md" with { type: "text" };
import act06S03Markdown from "./act06-s03.md" with { type: "text" };
import act06S02Markdown from "./act06-s02.md" with { type: "text" };
import act16S05Markdown from "./act16-s05.md" with { type: "text" };

/** Per-step Markdown prose files, imported at build time. */
export const STEP_MARKDOWN: Record<string, string> = {
  "act01-s01": act01S01Markdown,
  "act01-s02": act01S02Markdown,
  "act03-s01": act03S01Markdown,
  "act07-s02": act07S02Markdown,
  "act07-s08": act07S08Markdown,
  "act01-s03": act01S03Markdown,
  "act03-s02": act03S02Markdown,
  "act03-s03": act03S03Markdown,
  "act03-s04": act03S04Markdown,
  "act16-s04": act16S04Markdown,
  "act02-s02": act02S02Markdown,
  "act01-s04": act01S04Markdown,
  "act01-s05": act01S05Markdown,
  "act12-s01": act12S01Markdown,
  "act07-s01": act07S01Markdown,
  "act04-s01": act04S01Markdown,
  "act04-s02": act04S02Markdown,
  "act04-s03": act04S03Markdown,
  "act04-s04": act04S04Markdown,
  "act07-s03": act07S03Markdown,
  "act07-s04": act07S04Markdown,
  "act07-s05": act07S05Markdown,
  "act07-s06": act07S06Markdown,
  "act07-s07": act07S07Markdown,
  "act09-s02": act09S02Markdown,
  "act09-s01": act09S01Markdown,
  "act09-s03": act09S03Markdown,
  "act09-s04": act09S04Markdown,
  "act07-s09": act07S09Markdown,
  "act02-s04": act02S04Markdown,
  "act16-s03": act16S03Markdown,
  "act10-s01": act10S01Markdown,
  "act10-s02": act10S02Markdown,
  "act10-s03": act10S03Markdown,
  "act10-s04": act10S04Markdown,
  "act10-s05": act10S05Markdown,
  "act16-s06": act16S06Markdown,
  "act07-s10": act07S10Markdown,
  "act16-s02": act16S02Markdown,
  "act11-s01": act11S01Markdown,
  "act11-s02": act11S02Markdown,
  "act11-s03": act11S03Markdown,
  "act11-s04": act11S04Markdown,
  "act02-s01": act02S01Markdown,
  "act02-s03": act02S03Markdown,
  "act16-s01": act16S01Markdown,
  "act12-s02": act12S02Markdown,
  "act12-s03": act12S03Markdown,
  "act12-s04": act12S04Markdown,
  "act14-s01": act14S01Markdown,
  "act13-s01": act13S01Markdown,
  "act13-s02": act13S02Markdown,
  "act13-s03": act13S03Markdown,
  "act13-s04": act13S04Markdown,
  "act14-s02": act14S02Markdown,
  "act14-s03": act14S03Markdown,
  "act14-s04": act14S04Markdown,
  "act15-s01": act15S01Markdown,
  "act15-s02": act15S02Markdown,
  "act15-s03": act15S03Markdown,
  "act15-s04": act15S04Markdown,
  "act15-s05": act15S05Markdown,
  "act16-s07": act16S07Markdown,
  "act18-s04": act18S04Markdown,
  "act17-s01": act17S01Markdown,
  "act17-s02": act17S02Markdown,
  "act17-s03": act17S03Markdown,
  "act17-s04": act17S04Markdown,
  "act17-s05": act17S05Markdown,
  "act18-s01": act18S01Markdown,
  "act18-s02": act18S02Markdown,
  "act18-s03": act18S03Markdown,
  "act18-s05": act18S05Markdown,
  "act06-s04": act06S04Markdown,
  "act06-s01": act06S01Markdown,
  "act05-s04": act05S04Markdown,
  "act05-s03": act05S03Markdown,
  "act05-s02": act05S02Markdown,
  "act05-s01": act05S01Markdown,
  "act08-s01": act08S01Markdown,
  "act08-s02": act08S02Markdown,
  "act08-s03": act08S03Markdown,
  "act08-s04": act08S04Markdown,
  "act06-s03": act06S03Markdown,
  "act06-s02": act06S02Markdown,
  "act16-s05": act16S05Markdown,
};

function withMarkdown(content: StepContent, markdown: string): StepContent {
  return { ...content, markdown };
}

export const STEP_CONTENT: Record<string, StepContent> = {
  "act01-s01": withMarkdown(CHAPTER1_CONTENT["act01-s01"]!, act01S01Markdown),
  "act01-s02": withMarkdown(CHAPTER1_CONTENT["act01-s02"]!, act01S02Markdown),
  "act03-s01": withMarkdown(CHAPTER1_CONTENT["act03-s01"]!, act03S01Markdown),
  "act07-s02": withMarkdown(CHAPTER1_CONTENT["act07-s02"]!, act07S02Markdown),
  "act07-s08": withMarkdown(CHAPTER1_CONTENT["act07-s08"]!, act07S08Markdown),
  "act01-s03": withMarkdown(CHAPTER1_CONTENT["act01-s03"]!, act01S03Markdown),
  "act03-s02": withMarkdown(ACT03_S02_CONTENT, act03S02Markdown),
  "act03-s03": withMarkdown(ACT03_S03_CONTENT, act03S03Markdown),
  "act03-s04": withMarkdown(ACT03_S04_CONTENT, act03S04Markdown),
  "act16-s04": withMarkdown(ACT16_S04_CONTENT, act16S04Markdown),
  "act02-s02": withMarkdown(CHAPTER3_CONTENT["act02-s02"], act02S02Markdown),
  "act01-s04": withMarkdown(CHAPTER3_CONTENT["act01-s04"], act01S04Markdown),
  "act01-s05": withMarkdown(CHAPTER3_CONTENT["act01-s05"], act01S05Markdown),
  "act12-s01": withMarkdown(CHAPTER3_CONTENT["act12-s01"], act12S01Markdown),
  "act07-s01": withMarkdown(CHAPTER4_CONTENT["act07-s01"], act07S01Markdown),
  "act04-s01": withMarkdown(CHAPTER4_CONTENT["act04-s01"], act04S01Markdown),
  "act04-s02": withMarkdown(CHAPTER4_CONTENT["act04-s02"], act04S02Markdown),
  "act04-s03": withMarkdown(CHAPTER4_CONTENT["act04-s03"], act04S03Markdown),
  "act04-s04": withMarkdown(CHAPTER4_CONTENT["act04-s04"], act04S04Markdown),
  "act07-s03": withMarkdown(CHAPTER4_CONTENT["act07-s03"], act07S03Markdown),
  "act07-s04": withMarkdown(CHAPTER4_CONTENT["act07-s04"], act07S04Markdown),
  "act07-s05": withMarkdown(CHAPTER4_CONTENT["act07-s05"], act07S05Markdown),
  "act07-s06": withMarkdown(CHAPTER4_CONTENT["act07-s06"], act07S06Markdown),
  "act07-s07": withMarkdown(CHAPTER4_CONTENT["act07-s07"], act07S07Markdown),
  "act09-s02": withMarkdown(ACT09_S02_CONTENT, act09S02Markdown),
  "act09-s01": withMarkdown(CHAPTER7_CONTENT["act09-s01"], act09S01Markdown),
  "act09-s03": withMarkdown(CHAPTER7_CONTENT["act09-s03"], act09S03Markdown),
  "act09-s04": withMarkdown(CHAPTER7_CONTENT["act09-s04"], act09S04Markdown),
  "act07-s09": withMarkdown(CHAPTER7_CONTENT["act07-s09"], act07S09Markdown),
  "act02-s04": withMarkdown(CHAPTER7_CONTENT["act02-s04"], act02S04Markdown),
  "act16-s03": withMarkdown(CHAPTER7_CONTENT["act16-s03"], act16S03Markdown),
  "act10-s01": withMarkdown(CHAPTER8_CONTENT["act10-s01"], act10S01Markdown),
  "act10-s02": withMarkdown(CHAPTER8_CONTENT["act10-s02"], act10S02Markdown),
  "act10-s03": withMarkdown(CHAPTER8_CONTENT["act10-s03"], act10S03Markdown),
  "act10-s04": withMarkdown(CHAPTER8_CONTENT["act10-s04"], act10S04Markdown),
  "act10-s05": withMarkdown(CHAPTER8_CONTENT["act10-s05"], act10S05Markdown),
  "act16-s06": withMarkdown(CHAPTER8_CONTENT["act16-s06"], act16S06Markdown),
  "act07-s10": withMarkdown(CHAPTER9_CONTENT["act07-s10"], act07S10Markdown),
  "act16-s02": withMarkdown(CHAPTER9_CONTENT["act16-s02"], act16S02Markdown),
  "act11-s01": withMarkdown(CHAPTER9_CONTENT["act11-s01"], act11S01Markdown),
  "act11-s02": withMarkdown(CHAPTER9_CONTENT["act11-s02"], act11S02Markdown),
  "act11-s03": withMarkdown(CHAPTER9_CONTENT["act11-s03"], act11S03Markdown),
  "act11-s04": withMarkdown(CHAPTER9_CONTENT["act11-s04"], act11S04Markdown),
  "act02-s01": withMarkdown(CHAPTER10_CONTENT["act02-s01"], act02S01Markdown),
  "act02-s03": withMarkdown(CHAPTER10_CONTENT["act02-s03"], act02S03Markdown),
  "act16-s01": withMarkdown(CHAPTER10_CONTENT["act16-s01"], act16S01Markdown),
  "act12-s02": withMarkdown(CHAPTER10_CONTENT["act12-s02"], act12S02Markdown),
  "act12-s03": withMarkdown(CHAPTER10_CONTENT["act12-s03"], act12S03Markdown),
  "act12-s04": withMarkdown(CHAPTER10_CONTENT["act12-s04"], act12S04Markdown),
  "act14-s01": withMarkdown(CHAPTER12_CONTENT["act14-s01"], act14S01Markdown),
  "act13-s01": withMarkdown(CHAPTER11_CONTENT["act13-s01"], act13S01Markdown),
  "act13-s02": withMarkdown(CHAPTER11_CONTENT["act13-s02"], act13S02Markdown),
  "act13-s03": withMarkdown(CHAPTER11_CONTENT["act13-s03"], act13S03Markdown),
  "act13-s04": withMarkdown(CHAPTER11_CONTENT["act13-s04"], act13S04Markdown),
  "act14-s02": withMarkdown(CHAPTER12_CONTENT["act14-s02"], act14S02Markdown),
  "act14-s03": withMarkdown(CHAPTER12_CONTENT["act14-s03"], act14S03Markdown),
  "act14-s04": withMarkdown(CHAPTER12_CONTENT["act14-s04"], act14S04Markdown),
  "act15-s01": withMarkdown(CHAPTER13_CONTENT["act15-s01"], act15S01Markdown),
  "act15-s02": withMarkdown(CHAPTER13_CONTENT["act15-s02"], act15S02Markdown),
  "act15-s03": withMarkdown(CHAPTER13_CONTENT["act15-s03"], act15S03Markdown),
  "act15-s04": withMarkdown(CHAPTER13_CONTENT["act15-s04"], act15S04Markdown),
  "act15-s05": withMarkdown(CHAPTER13_CONTENT["act15-s05"], act15S05Markdown),
  "act16-s07": withMarkdown(CHAPTER13_CONTENT["act16-s07"], act16S07Markdown),
  "act18-s04": withMarkdown(CHAPTER13_CONTENT["act18-s04"], act18S04Markdown),
  "act17-s01": withMarkdown(CHAPTER14_CONTENT["act17-s01"], act17S01Markdown),
  "act17-s02": withMarkdown(CHAPTER14_CONTENT["act17-s02"], act17S02Markdown),
  "act17-s03": withMarkdown(CHAPTER14_CONTENT["act17-s03"], act17S03Markdown),
  "act17-s04": withMarkdown(CHAPTER14_CONTENT["act17-s04"], act17S04Markdown),
  "act17-s05": withMarkdown(CHAPTER14_CONTENT["act17-s05"], act17S05Markdown),
  "act18-s01": withMarkdown(CHAPTER15_CONTENT["act18-s01"], act18S01Markdown),
  "act18-s02": withMarkdown(CHAPTER15_CONTENT["act18-s02"], act18S02Markdown),
  "act18-s03": withMarkdown(CHAPTER15_CONTENT["act18-s03"], act18S03Markdown),
  "act18-s05": withMarkdown(CHAPTER15_CONTENT["act18-s05"], act18S05Markdown),
  "act06-s04": withMarkdown(CHAPTER5_CONTENT["act06-s04"], act06S04Markdown),
  "act06-s01": withMarkdown(CHAPTER5_CONTENT["act06-s01"], act06S01Markdown),
  "act05-s04": withMarkdown(CHAPTER5_CONTENT["act05-s04"], act05S04Markdown),
  "act05-s03": withMarkdown(CHAPTER5_CONTENT["act05-s03"], act05S03Markdown),
  "act05-s02": withMarkdown(CHAPTER5_CONTENT["act05-s02"], act05S02Markdown),
  "act05-s01": withMarkdown(CHAPTER5_CONTENT["act05-s01"], act05S01Markdown),
  "act08-s01": withMarkdown(CHAPTER6_CONTENT["act08-s01"], act08S01Markdown),
  "act08-s02": withMarkdown(CHAPTER6_CONTENT["act08-s02"], act08S02Markdown),
  "act08-s03": withMarkdown(CHAPTER6_CONTENT["act08-s03"], act08S03Markdown),
  "act08-s04": withMarkdown(CHAPTER6_CONTENT["act08-s04"], act08S04Markdown),
  "act06-s03": withMarkdown(CHAPTER6_CONTENT["act06-s03"], act06S03Markdown),
  "act06-s02": withMarkdown(CHAPTER6_CONTENT["act06-s02"], act06S02Markdown),
  "act16-s05": withMarkdown(CHAPTER6_CONTENT["act16-s05"], act16S05Markdown),
};

export function getStepContent(stepId: string): StepContent | null {
  return STEP_CONTENT[stepId] ?? null;
}

/** Raw Markdown prose for a step, when its prose lives in `./<stepId>.md`. */
export function getStepMarkdown(stepId: string): string | null {
  return STEP_MARKDOWN[stepId] ?? null;
}

/** Test helper: all authored step ids in canonical path order. */
export function authoredStepIds(): string[] {
  return STEPS.map(({ id }) => id).filter((id) => Object.hasOwn(STEP_CONTENT, id));
}
