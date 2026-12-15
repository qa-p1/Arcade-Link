// Verifies the rendered clips: present, mono 48 kHz 16-bit, short, peak at -18 dBFS.
import { readFileSync, existsSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { join, dirname } from 'node:path';
import { CLIPS, RATE, PEAK_DBFS, maxLen } from './clips.mjs';

const dir = join(dirname(fileURLToPath(import.meta.url)), '../../assets/sounds/glass');
let bad = 0;
const fail = (n, why) => { bad++; console.error(`FAIL ${n}: ${why}`); };
for (const name of CLIPS) {
  const p = join(dir, `${name}.wav`);
  if (!existsSync(p)) { fail(name, 'missing'); continue; }
  const b = readFileSync(p);
  if (b.toString('ascii', 0, 4) !== 'RIFF' || b.toString('ascii', 8, 12) !== 'WAVE') { fail(name, 'not WAV'); continue; }
  const ch = b.readUInt16LE(22), rate = b.readUInt32LE(24), bits = b.readUInt16LE(34);
  if (ch !== 1 || rate !== RATE || bits !== 16) { fail(name, `format ${ch}ch ${rate}Hz ${bits}bit`); continue; }
  const data = b.readUInt32LE(40), n = data / 2, secs = n / RATE;
  if (secs > maxLen(name)) fail(name, `too long ${secs.toFixed(3)}s`);
  let peak = 0;
  for (let i = 0; i < n; i++) peak = Math.max(peak, Math.abs(b.readInt16LE(44 + i * 2)));
  if (peak >= 32767) fail(name, 'clips at full scale');
  const db = 20 * Math.log10(peak / 32767);
  if (Math.abs(db - PEAK_DBFS) > 0.5) fail(name, `peak ${db.toFixed(2)} dBFS`);
}
if (bad) { console.error(`${bad} problem(s)`); process.exit(1); }
console.log(`ok: ${CLIPS.length} clips`);
