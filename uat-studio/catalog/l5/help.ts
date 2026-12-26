import type { HelpContent } from "./types.ts";

// Transcribed verbatim from design/16-uat-redesign/build/screens/10-reset-help-notes.md.
export const HELP_CONTENT: HelpContent = {
  "h1": "How to read this wall",
  "sections": [
    {
      "title": "The wall",
      "body": "Every screen carries the same wall strip: shop → payment gateway → bank with 18 area outlines. A solid plaque is a part that exists; a dashed outline with a red tag is a missing part and the pain it prevents. The brass pin and the line \"You are here\" show your place. Nothing is locked."
    },
    {
      "title": "Terms",
      "body": "The first time a word from the term list appears on a screen, its short meaning is shown beside it in parentheses. Every occurrence is clickable; the panel shows the full meaning and, under For developers, the Rust reference. The panel closes with Close or Escape and returns focus to the word."
    },
    {
      "title": "Action blocks",
      "body": "Every action has six labelled facts: Where, Do, Enter, See, Meaning, If not. Where names the app, who is signed in, the menu path and a direct link. Enter gives exact values or says where to read them. If not gives the real cause and fix."
    },
    {
      "title": "Folds",
      "body": "How it works and Proof are closed by default. They explain the mechanism and show the records, endpoint, response, database change or source line. A fold never contains a step you must do; everything needed to act is on the surface."
    },
    {
      "title": "By hand and Data Lab",
      "body": "A preparation opens on the By hand tab first. Data Lab (quick) is one click away and performs preparation only: resetting/creating the Sandbox practice workspace or setting the bank fault. It never performs the behaviour under test and never signs you in. Both ways end at the same You are ready when read-only check."
    },
    {
      "title": "Read-only verification",
      "body": "Check now asks the UAT server to read real product state and compare it with the expected facts. The server returns Passed, Failed, Blocked or NOT VERIFIED with what it observed. Nothing is self-ticked; there is no mark-as-done box."
    },
    {
      "title": "Secrets",
      "body": "Passwords are handed to you privately. Never write passwords, tokens, one-time test tokens, OTP codes or database URLs into a note, file or screenshot. The UAT never asks you to paste a secret into a page."
    },
    {
      "title": "Language",
      "body": "The tutorial text is English. The navigation, buttons and state labels also work in Arabic (right-to-left) using the language button in the top bar."
    },
    {
      "title": "Direct links",
      "body": "Every screen has its own address. Opening a bookmarked step directly shows where it sits on the wall, explains its terms and includes any prerequisite reminder with a link to the full explanation; it does not assume you followed the earlier pages."
    },
    {
      "title": "Where the records live",
      "body": "Admin portal (:8080), Merchant portal (:8085 public :8082), Checkout portal (:8083 public :8086), Fake Rails portal (https://127.0.0.1:8447), Maildev (:1080), UAT Studio (:5299 direct, :8448 with basic auth). Port numbers are addresses, not names: the UAT always names the app too."
    }
  ]
};
