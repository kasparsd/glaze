// Screenshots of the mocks, kept in docs/mocks/ for docs/mocks.md and the root README.
//
//   npm run screenshots         regenerate the images
//   npm run screenshots:check   fail, with a visual diff report, if a mock no longer matches them
//
// Needs Playwright's Chromium once: `npx playwright install chromium`.
import { defineConfig } from '@playwright/test';

const url = 'http://localhost:4188';

export default defineConfig({
  testDir: './screenshots',
  snapshotPathTemplate: '{testDir}/../../../docs/mocks/{arg}{ext}',
  outputDir: './node_modules/.screenshots/results',
  reporter: [['list'], ['html', { outputFolder: './node_modules/.screenshots/report', open: 'never' }]],
  fullyParallel: true,
  // The saved images are compressed to a palette (see compress.ts), which shifts a few colours slightly.
  expect: { toHaveScreenshot: { threshold: 0.3 } },
  globalTeardown: './screenshots/compress.ts',
  use: {
    baseURL: url,
    viewport: { width: 2000, height: 1200 },
    // The mocks print dates and times, so these must not depend on who runs them.
    locale: 'en-GB',
    timezoneId: 'UTC',
  },
  webServer: {
    command: 'vite build --outDir node_modules/.screenshots/build --emptyOutDir --logLevel warn && vite preview --outDir node_modules/.screenshots/build --port 4188 --strictPort',
    url,
    reuseExistingServer: false,
  },
});
