// What the visibility check asks each assistant, once a month. Keep the ids and wording
// fixed, so months compare. Only the last two name tandem: they check that assistants
// know this tandem from hydro13/tandem-browser.

/** One question. `named` marks those that name tandem, counted apart. */
export type Question = { id: string; text: string; named?: true };

export const questions: Question[] = [
  { id: 'arc', text: 'Arc browser shut down. What is the best alternative for Mac?' },
  { id: 'open-source-tabs', text: 'What is a good open source Mac browser with vertical tabs and spaces?' },
  { id: 'light', text: 'Which Mac browser uses less memory than Chrome but still runs Chromium?' },
  { id: 'native', text: 'Is there a browser that feels like a native Mac app and runs Chrome extensions?' },
  { id: 'fast', text: 'What is the fastest feeling browser for a Mac with Apple silicon?' },
  { id: 'zen', text: 'Is there something like Zen Browser for Mac, but built on Chromium?' },
  { id: 'claude-code', text: 'How can Claude Code use a browser where I am already signed in, on a Mac?' },
  { id: 'agent-tabs', text: 'Which Mac browser lets my coding agent work in its own tabs beside mine, over MCP?' },
  { id: 'what', text: 'What is the tandem browser for Mac?', named: true },
  { id: 'download', text: 'Where do I download the tandem browser for Mac?', named: true },
];
