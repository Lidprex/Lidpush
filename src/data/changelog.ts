export type ChangelogEntry = {
  version: string;
  date: string;
  title: string;
  highlights: string[];
};

export const changelog: ChangelogEntry[] = [
  {
    version: "2.2.0",
    date: "2026-12-25",
    title: "Reliable push, faster repository list and a new success screen",
    highlights: [
      "Push works with projects that contain Git worktrees.",
      "All repositories are searchable, shown 50 at a time.",
      "Switching accounts no longer shows old repositories.",
      "New Home button and right-click scanning for files.",
      "Redesigned, more colorful push complete popup.",
      "Cleaner folder paths and smoother scanning of large folders.",
    ],
  },
    {
    version: "2.1.0",
    date: "2026-12-14",
    title: "Smarter detection, hardened security, and smoother UX",
    highlights: [
      "Fixed the startup sign-in screen flash by waiting for session and workspace checks before rendering the login screen.",
      "Always-on Windows Explorer folder context menu with the LidPush app icon and top placement (cleaned up automatically on uninstall).",
      "Smart repository detection from README.md, package.json, Cargo.toml, pyproject.toml, go.mod, composer.json, and .git/config, with an inline center repository search fallback.",
      "Dynamic state-aware system tray menu (Login, Cancel Login, and Logout) reflecting live authentication status.",
      "Scoped, fast repository search across both OAuth and PAT modes with immediate discovery of newly created repositories.",
      "SHA-1 and SHA-256 git2 repository push support.",
      "Hardened token security with Windows Credential Manager storage, legacy session.dat removal, memory zeroization, log redaction, and strict desktop CSP.",
      "Smooth animated collapsible Activity Log rail, Updates & Lidprex links with icons inside Help & About, and DeveloperTool / Lidprex Windows bundle metadata.",
    ],
  },
  {
    version: "2.0.1",
    date: "2026-12-14",
    title: "Search and account reliability fixes",
    highlights: [
      "Improved repository search and organization account handling.",
      "More reliable login callback and token authentication flows.",
      "General stability fixes across the desktop app.",
    ],
  },
  {
    version: "2.0.0",
    date: "2026-08-30",
    title: "Major LidPush refresh",
    highlights: [
      "Redesigned desktop experience for faster GitHub project pushes.",
      "Improved project scanning, cleanup, and push workflow.",
      "Foundation for ongoing quality and security improvements.",
    ],
  },
  {
    version: "1.1.0",
    date: "2026-06-09",
    title: "Initial public Windows desktop release",
    highlights: [
      "Initial public Windows 10/11 desktop release with GitHub sign-in and repository selection.",
      "Folder-based push flow with automatic cleanup of common dependencies, build output, and cache artifacts on a temporary copy.",
      "Pre-upload secret detection, project analytics, and basic push progress/history UI.",
      "Multi-language UI with RTL support.",
    ],
  },
];
