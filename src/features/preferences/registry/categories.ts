import { definitions } from "../schemas/model";
export const categories = [
  {
    name: "General",
    description: "Defaults for new repositories.",
    dependency:
      "Auto-fetch, prune, pull strategy and graph retrieval limits require the remote and history workflows. They are not implemented yet.",
    aliases: ["fetch", "pull", "prune", "branch", "init"],
  },
  {
    name: "Profiles",
    description: "Preferences currently use the Default profile.",
    dependency:
      "Profile management and profile-specific repository tabs require J10. Backend preference records are scoped by profile.",
    aliases: ["identity", "accounts"],
  },
  {
    name: "SSH",
    description: "System SSH verification remains enabled.",
    dependency:
      "Key selection, key generation and account credential management require the keychain/authentication service.",
    aliases: ["keys", "authentication"],
  },
  {
    name: "Integrations",
    description: "Hosting and issue providers.",
    dependency:
      "Provider connections are not implemented. No accounts or tokens are collected.",
    aliases: ["github", "gitlab"],
  },
  {
    name: "Appearance",
    description: "Choose an original palette and follow system appearance.",
    dependency:
      "Custom theme editing and graph/editor/terminal-specific rendering will arrive with their owning features.",
    aliases: ["theme", "colors", "system", "dark", "light"],
  },
  {
    name: "Editor",
    description: "Editor and diff display preferences.",
    dependency: "The diff/editor feature is not implemented yet.",
    aliases: ["diff", "monaco", "wrap"],
  },
  {
    name: "Terminal",
    description: "Shell, fonts and terminal colors.",
    dependency: "The PTY terminal feature is not implemented yet.",
    aliases: ["shell", "xterm"],
  },
  {
    name: "External Tools",
    description: "Editors, diff tools and merge tools.",
    dependency:
      "External-tool execution is not implemented. No tool runs from this page.",
    aliases: ["ide", "vscode"],
  },
  {
    name: "Notifications",
    description: "Notification delivery and privacy.",
    dependency:
      "OS notifications and notification preferences are not implemented yet.",
    aliases: ["toast", "sound"],
  },
  {
    name: "Shortcuts",
    description:
      "Ctrl/Cmd+P opens commands; Ctrl/Cmd+, opens Preferences; Ctrl/Cmd+O opens a repository.",
    dependency:
      "Shortcut remapping requires J17. These shortcuts are fixed for now.",
    aliases: ["keyboard", "commands"],
  },
  {
    name: "Signing",
    description: "Commit and tag signatures.",
    dependency: "Signing controls require the commit and tag workflows.",
    aliases: ["gpg", "signature"],
  },
  {
    name: "Agents",
    description: "Optional coding agents and AI.",
    dependency:
      "No agents or AI services are enabled or installed. Agent preferences require explicit adapters and consent.",
    aliases: ["ai", "models"],
  },
  {
    name: "Privacy",
    description:
      "Local repositories stay local. GitDesk includes no analytics or AI requests.",
    dependency:
      "Credential clearing, diagnostic exports and crash-report preview require their underlying services.",
    aliases: ["telemetry", "security"],
  },
  {
    name: "Network",
    description: "Verified HTTPS and strict SSH host checking.",
    dependency:
      "Git transport proxy, CA bundle and offline mode are available below. Provider APIs, updater networking and enterprise policy are not implemented.",
    aliases: ["proxy", "ca", "offline"],
  },
  {
    name: "Experimental",
    description: "Optional feature flags.",
    dependency: "No experimental features are registered yet.",
    aliases: ["flags"],
  },
  {
    name: "Organization",
    description: "Independent organization capabilities.",
    dependency:
      "No organization service is implemented; no membership or license claims are made.",
    aliases: ["team", "enterprise"],
  },
  {
    name: "Repository",
    description: "Repository-scoped Git configuration.",
    dependency:
      "Repository preferences require scoped Git config inspection and mutation previews.",
    aliases: ["hooks", "lfs", "sparse"],
  },
  {
    name: "Backup",
    description: "Settings backup and import.",
    dependency:
      "Portable nonsecret export/import with preview is available below. Full profile/category reset and schema upgrades remain under development.",
    aliases: ["export", "import", "reset"],
  },
  {
    name: "Accessibility",
    description: "Interface scale and reduced motion.",
    dependency:
      "Localization and a complete screen-reader audit are still pending.",
    aliases: ["zoom", "contrast", "font", "motion", "language"],
  },
] as const;
export function searchCategories(query: string) {
  const words = query.toLowerCase().trim().split(/\s+/).filter(Boolean);
  return categories.filter((c) =>
    words.every((word) =>
      `${c.name} ${c.description} ${c.dependency} ${c.aliases.join(" ")} ${definitions
        .filter((d) => d.category === c.name)
        .map((d) => `${d.label} ${d.description} ${d.aliases.join(" ")}`)
        .join(" ")}`
        .toLowerCase()
        .includes(word),
    ),
  );
}
