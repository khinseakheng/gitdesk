# Preferences screenshot evidence

No screenshots have been captured. The authored browser workflow loads actual production assets and saves six palette images at both 1440x900 and 1024x700, plus a 150% accessibility image. It exercises OS appearance changes, explicit override, search, branch drafts, persisted init defaults, restart and command palette entry without mocking Git or native success.

After `npm run build`, run `GITDESK_CHROMIUM=/path/to/chromium npm run test:ui`. Chromium in this sandbox exits during crashpad startup because setsockopt is denied; no workflow assertion has run here. Test source is not pass evidence. Native Tauri settings, menu, persistence, cross-window events and Git workflows need separate desktop acceptance. No illustrative or reference-product image substitutes for a screenshot.
