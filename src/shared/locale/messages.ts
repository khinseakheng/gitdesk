import english from "./locales/en.json";
export type MessageKey = keyof typeof english;
/** English is the shipping language. A new language must cover all critical messages first. */
export function t(key: MessageKey): string {
  return english[key];
}
/** Only for curated registry labels/descriptions; never use this for repository or user names. */
export function translateLabel(englishText: string): string {
  return Object.hasOwn(english, englishText)
    ? english[englishText as MessageKey]
    : englishText;
}
export const supportedLanguages = ["en"] as const;
