export const commands = [
  {
    id: "preferences.open",
    label: "Open Preferences",
    description: "Theme, initial branch and accessibility settings",
    keywords: "settings appearance theme",
  },
  {
    id: "appearance.cycle",
    label: "Cycle appearance mode",
    description: "Switch between dark, light and system appearance",
    keywords: "theme dark light system",
  },
  {
    id: "repository.open",
    label: "Open repository",
    description: "Open a local Git repository",
    keywords: "folder git",
  },
] as const;
export type CommandId = (typeof commands)[number]["id"];
export function findCommands(query: string) {
  const words = query.toLowerCase().trim().split(/\s+/).filter(Boolean);
  return commands.filter((command) =>
    words.every((word) =>
      `${command.label} ${command.description} ${command.keywords}`
        .toLowerCase()
        .includes(word),
    ),
  );
}
