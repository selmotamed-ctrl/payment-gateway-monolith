import { STEPS_METADATA } from "../../catalog/l5/index.ts";
import type { ScreenMeta } from "../../catalog/l5/types.ts";
import { t } from "./i18n.ts";

// Authored navigation maps from screens/00-shell-navigation.md.
export const NAV_LINKS: Array<[string, string]> = [
  ["navHome", "/"],
  ["navCaseA", "/case-a"],
  ["navCaseB", "/case-b"],
  ["navAllAreas", "/areas"],
  ["navDataLab", "/data-lab"],
  ["navStates", "/states"],
  ["navHelp", "/help"],
  ["navNotes", "/notes"],
  ["navReset", "/reset"],
];

export const FOOTER_LINKS: Array<[string, string]> = [
  ["navHome", "/"],
  ["navAllAreas", "/areas"],
  ["navDataLab", "/data-lab"],
  ["navStates", "/states"],
  ["navReset", "/reset"],
  ["navHelp", "/help"],
  ["navNotes", "/notes"],
];

export interface JumpLink {
  label: string;
  href: string;
}

// Exact ordered list from screens/00-shell-navigation.md: the ten base routes, then
// the seven Case A step titles, then the five Case B step titles from data/steps.md.
export function jumpLinks(): JumpLink[] {
  const base: JumpLink[] = [
    { label: t("navHome"), href: "/" },
    { label: t("navCaseA"), href: "/case-a" },
    { label: t("navCaseB"), href: "/case-b" },
    { label: "A13", href: "/areas/A13" },
    { label: t("navAllAreas"), href: "/areas" },
    { label: t("navDataLab"), href: "/data-lab" },
    { label: t("navStates"), href: "/states" },
    { label: t("navHelp"), href: "/help" },
    { label: t("navReset"), href: "/reset" },
    { label: t("navNotes"), href: "/notes" },
  ];
  const stepIds = [
    ...Array.from({ length: 7 }, (_, i) => `case-a-step-${i + 1}`),
    ...Array.from({ length: 5 }, (_, i) => `case-b-step-${i}`),
  ];
  const steps = stepIds
    .map((id) => STEPS_METADATA.find((s) => s.id === id))
    .filter((s): s is ScreenMeta => Boolean(s))
    .map((s) => ({ label: s.title, href: s.path }));
  return [...base, ...steps];
}
