/** The native loader has already removed configured comment lines. */
export function splitCommitTemplate(text: string) {
  const [summary = "", ...lines] = text
    .replaceAll("\r\n", "\n")
    .trim()
    .split("\n");
  const body = lines.join("\n").trim();
  const encoder = new TextEncoder();
  if (
    encoder.encode(summary).length > 200 ||
    encoder.encode(body).length > 16000
  ) {
    throw new Error("Template summary or body exceeds commit message limits.");
  }
  return { summary, body };
}
