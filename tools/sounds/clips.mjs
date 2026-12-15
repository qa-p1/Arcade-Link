// Every clip the kit ships, by file name (assets/sounds/glass/<name>.wav).
export const CLIPS = [
  'open', 'close', 'tick', 'tick-0', 'tick-1', 'tick-2', 'tick-3', 'tick-4', 'tick-5',
  'nav', 'select', 'sub', 'nope', 'success', 'error', 'none', 'pop', 'dip', 'arm',
  'capture', 'detect', 'go', 'undo', 'copy', 'synced', 'received', 'pin', 'del',
  'paired', 'switch-on', 'switch-off', 'sweep', 'snip', 'notify',
  'wood-show', 'wood-wake', 'wood-drop', 'wood-stack', 'wood-lift', 'wood-out', 'wood-clear',
];
export const RATE = 48000;
export const PEAK_DBFS = -18;
// Caps keep every approved bench sound whole to -48 dB; all stay under the 1 s guidance.
export const maxLen = (name) => (name === 'paired' ? 0.9 : 0.45);
