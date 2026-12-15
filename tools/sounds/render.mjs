// Renders every clip in clips.mjs to assets/sounds/glass/<name>.wav:
// mono, 48 kHz, 16-bit, peak normalised to -18 dBFS, silent tail trimmed.
import { OfflineAudioContext } from 'node-web-audio-api';
import { writeFileSync, mkdirSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { join, dirname } from 'node:path';
import { bind, R, SH } from './recipes.mjs';
import { CLIPS, RATE, PEAK_DBFS, maxLen } from './clips.mjs';

const out = join(dirname(fileURLToPath(import.meta.url)), '../../assets/sounds/glass');
const WOOD = { show: 'sshow', wake: 'swake', drop: 'sdrop', stack: 'sstack', lift: 'slift', out: 'sout', clear: 'sclear' };

function recipe(name) {
  let m;
  if ((m = /^tick-(\d)$/.exec(name))) return (b, t) => R.tick(b, t, Number(m[1]));
  if (name === 'switch-on') return (b, t) => R.switch(b, t, true);
  if (name === 'switch-off') return (b, t) => R.switch(b, t, false);
  if ((m = /^wood-(\w+)$/.exec(name))) return SH.wood[WOOD[m[1]]];
  if (!R[name]) throw new Error(`no recipe for ${name}`);
  return R[name];
}

// Trim the tail once it falls 48 dB under the peak, then fade the last 10 ms.
function trim(d, cap) {
  let peak = 0;
  for (const s of d) peak = Math.max(peak, Math.abs(s));
  const floor = peak * 10 ** (-48 / 20);
  let end = d.length;
  while (end > 1 && Math.abs(d[end - 1]) < floor) end--;
  end = Math.min(end + Math.round(RATE * 0.005), d.length, Math.round(RATE * cap));
  const x = d.slice(0, end), fade = Math.min(Math.round(RATE * 0.01), end);
  for (let i = 0; i < fade; i++) x[end - 1 - i] *= i / fade;
  return { x, peak };
}

function wav(samples) {
  const b = Buffer.alloc(44 + samples.length * 2);
  b.write('RIFF', 0); b.writeUInt32LE(36 + samples.length * 2, 4); b.write('WAVE', 8);
  b.write('fmt ', 12); b.writeUInt32LE(16, 16); b.writeUInt16LE(1, 20); b.writeUInt16LE(1, 22);
  b.writeUInt32LE(RATE, 24); b.writeUInt32LE(RATE * 2, 28); b.writeUInt16LE(2, 32); b.writeUInt16LE(16, 34);
  b.write('data', 36); b.writeUInt32LE(samples.length * 2, 40);
  samples.forEach((s, i) => b.writeInt16LE(Math.max(-32767, Math.min(32767, Math.round(s * 32767))), 44 + i * 2));
  return b;
}

mkdirSync(out, { recursive: true });
for (const name of CLIPS) {
  const ctx = new OfflineAudioContext(1, RATE * 1.5, RATE);
  bind(ctx);
  const bus = ctx.createGain();
  bus.connect(ctx.destination);
  recipe(name)(bus, 0.0);
  const buf = await ctx.startRendering();
  const { x } = trim(buf.getChannelData(0), maxLen(name));
  let peak = 0;
  for (const s of x) peak = Math.max(peak, Math.abs(s));
  const g = 10 ** (PEAK_DBFS / 20) / peak;
  const y = x.map((s) => s * g);
  writeFileSync(join(out, `${name}.wav`), wav(y));
  console.log(`${name.padEnd(12)} ${(y.length / RATE).toFixed(3)}s`);
}
